//! Recent documents shown on the New Tab page.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};
use lru::LruCache;

use crate::settings::ReadingHistory;
use crate::ui::icons::{paint_close, render_adobe_button};
use crate::ui::theme::{Theme, ThemePalette};

const CARD_SIZE: egui::Vec2 = vec2(172.0, 248.0);
const PREVIEW_HEIGHT: f32 = 168.0;
const CARD_GAP: f32 = 16.0;
/// Previews kept in memory, about 0.2 MB each.
const MAX_PREVIEWS: usize = 64;

pub enum RecentAction {
    Open(PathBuf),
    OpenDialog,
    TogglePin(String),
    Remove(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecentItem {
    /// Key in `ReadingHistory`
    pub key: String,
    pub name: String,
    pub folder: String,
    pub page: usize,
    pub updated_at: u64,
    pub pinned: bool,
    pub exists: bool,
}

enum Preview {
    Requested,
    Ready(egui::TextureHandle),
    Unavailable,
}

pub struct RecentDocs {
    pub query: String,
    items: Vec<RecentItem>,
    refreshed: Option<Instant>,
    previews: LruCache<String, Preview>,
}

impl Default for RecentDocs {
    fn default() -> Self {
        Self {
            query: String::new(),
            items: Vec::new(),
            refreshed: None,
            previews: LruCache::new(NonZeroUsize::new(MAX_PREVIEWS).expect("non-zero")),
        }
    }
}

/// Lists history entries, pinned first, then most recently read.
fn build_items(history: &ReadingHistory) -> Vec<RecentItem> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut items: Vec<RecentItem> = history
        .entries
        .iter()
        .map(|(key, pos)| {
            let path = Path::new(key);
            let text = |s: Option<&std::ffi::OsStr>| {
                s.map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            let folder = text(path.parent().map(Path::as_os_str));
            RecentItem {
                key: key.clone(),
                name: text(path.file_name()),
                folder: match folder.strip_prefix(&home) {
                    Some(rest) if !home.is_empty() => format!("~{rest}"),
                    _ => folder,
                },
                page: pos.current_page,
                updated_at: pos.updated_at,
                pinned: pos.pinned,
                exists: path.is_file(),
            }
        })
        .collect();
    items.sort_by(|a, b| {
        (b.pinned, b.updated_at)
            .cmp(&(a.pinned, a.updated_at))
            .then_with(|| a.key.cmp(&b.key))
    });
    items
}

fn matches_query(item: &RecentItem, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || item.name.to_lowercase().contains(&query)
        || item.folder.to_lowercase().contains(&query)
}

fn relative_time(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match secs {
        0..=59 => "Just now".to_string(),
        60..=3_599 => plural(secs / 60, "minute"),
        3_600..=86_399 => plural(secs / 3_600, "hour"),
        86_400..=2_591_999 => plural(secs / 86_400, "day"),
        2_592_000..=31_535_999 => plural(secs / 2_592_000, "month"),
        _ => plural(secs / 31_536_000, "year"),
    }
}

/// Paints one line of text, shortened with an ellipsis to fit `width`.
fn paint_line(ui: &egui::Ui, pos: egui::Pos2, width: f32, text: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_string(),
        FontId::proportional(size),
        color,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

impl RecentDocs {
    /// Forces the list to be rebuilt on the next frame.
    pub fn invalidate(&mut self) {
        self.refreshed = None;
    }

    pub fn set_preview(
        &mut self,
        ctx: &egui::Context,
        key: String,
        image: Option<crate::pdf::types::ThumbnailImage>,
    ) {
        let preview = match image {
            Some(img) => {
                let pixels = egui::ColorImage::from_rgba_unmultiplied(img.size, &img.rgba);
                Preview::Ready(ctx.load_texture(
                    format!("preview-{key}"),
                    pixels,
                    egui::TextureOptions::LINEAR,
                ))
            }
            None => Preview::Unavailable,
        };
        self.previews.put(key, preview);
    }

    #[cfg(test)]
    pub fn has_preview(&self, key: &str) -> bool {
        matches!(self.previews.peek(key), Some(Preview::Ready(_)))
    }

    /// Draws the New Tab page. Files needing a preview are passed to `request_preview`.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        history: &ReadingHistory,
        palette: &ThemePalette,
        mut request_preview: impl FnMut(&str),
    ) -> Option<RecentAction> {
        // Checking that files still exist touches the disk, so do not do it every frame
        if self
            .refreshed
            .is_none_or(|t| t.elapsed() > Duration::from_secs(5))
        {
            self.items = build_items(history);
            self.refreshed = Some(Instant::now());
        }

        let mut action = None;
        if self.items.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(100.0);
                ui.heading(egui::RichText::new("New Tab").size(24.0).strong());
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(
                        "Open a PDF. Documents you read will appear here so you can continue later.",
                    )
                    .color(palette.text_muted)
                    .size(14.0),
                );
                ui.add_space(20.0);
                if render_adobe_button(ui, "Open Document", true).clicked() {
                    action = Some(RecentAction::OpenDialog);
                }
            });
            return action;
        }

        let pitch = CARD_SIZE + egui::Vec2::splat(CARD_GAP);
        let usable = (ui.available_width() - 48.0).max(CARD_SIZE.x);
        let columns = (((usable + CARD_GAP) / pitch.x).floor() as usize).clamp(1, 7);
        let grid_w = columns as f32 * pitch.x - CARD_GAP;
        let margin = ((ui.available_width() - grid_w) / 2.0).max(8.0);

        ui.add_space(28.0);
        ui.horizontal(|ui| {
            ui.add_space(margin);
            ui.label(
                egui::RichText::new("Recent documents")
                    .size(20.0)
                    .strong()
                    .color(palette.text_primary),
            );
            // The remaining controls end at the right edge of the grid
            let right_w = (ui.available_width() - margin).max(0.0);
            ui.allocate_ui_with_layout(
                vec2(right_w, 32.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if render_adobe_button(ui, "Open Document", true).clicked() {
                        action = Some(RecentAction::OpenDialog);
                    }
                    ui.add_space(8.0);
                    let width = ui.available_width().clamp(0.0, 220.0);
                    if width > 80.0 {
                        ui.visuals_mut().widgets.inactive.bg_stroke =
                            egui::Stroke::new(1.0_f32, palette.border_subtle);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.query)
                                .hint_text("Search recent")
                                .margin(egui::Margin::symmetric(8, 6))
                                .desired_width(width - 16.0),
                        );
                    }
                },
            );
        });
        ui.add_space(16.0);

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let shown: Vec<&RecentItem> = self
            .items
            .iter()
            .filter(|i| matches_query(i, &self.query))
            .collect();
        let previews = &mut self.previews;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if shown.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.label(
                            egui::RichText::new("No recent documents match your search.")
                                .color(palette.text_muted),
                        );
                    });
                    return;
                }
                let rows = shown.len().div_ceil(columns);
                let (area, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), rows as f32 * pitch.y),
                    Sense::hover(),
                );
                for (i, item) in shown.iter().enumerate() {
                    let cell = vec2((i % columns) as f32, (i / columns) as f32);
                    let origin = area.min + vec2(margin, 4.0) + cell * pitch;
                    let rect = Rect::from_min_size(origin, CARD_SIZE);
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    if item.exists && previews.get(&item.key).is_none() {
                        previews.put(item.key.clone(), Preview::Requested);
                        request_preview(&item.key);
                    }
                    if let Some(a) = card(ui, rect, item, previews.peek(&item.key), now, palette) {
                        action = Some(a);
                    }
                }
            });
        action
    }
}

fn card(
    ui: &mut egui::Ui,
    rect: Rect,
    item: &RecentItem,
    preview: Option<&Preview>,
    now: u64,
    palette: &ThemePalette,
) -> Option<RecentAction> {
    let id = ui.id().with(("recent", &item.key));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&item.key);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("Open {}", item.name),
        )
    });
    let hovered = ui.rect_contains_pointer(rect);
    let active = hovered || response.has_focus();
    let painter = ui
        .painter()
        .with_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));

    painter.rect(
        rect,
        Theme::RADIUS,
        if active {
            palette.bg_panel_hover
        } else {
            palette.card_bg
        },
        Stroke::new(
            1.0_f32,
            if active {
                Theme::ACCENT_PRIMARY
            } else {
                palette.card_border
            },
        ),
        StrokeKind::Inside,
    );

    let frame = Rect::from_min_size(rect.min, vec2(rect.width(), PREVIEW_HEIGHT)).shrink(10.0);
    if let Some(Preview::Ready(texture)) = preview {
        let size = texture.size_vec2();
        let scale = (frame.width() / size.x).min(frame.height() / size.y);
        let page = Rect::from_center_size(frame.center(), size * scale);
        let tint = if item.exists {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(90)
        };
        painter.image(
            texture.id(),
            page,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            tint,
        );
        painter.rect_stroke(
            page,
            0.0,
            Stroke::new(1.0_f32, palette.card_border),
            StrokeKind::Outside,
        );
    } else {
        let page = Rect::from_center_size(frame.center(), vec2(104.0, frame.height()));
        painter.rect_filled(page, 3.0, palette.bg_elevated);
        // No text while a preview is on its way, so the card does not flicker
        if !matches!(preview, Some(Preview::Requested)) {
            painter.text(
                page.center(),
                Align2::CENTER_CENTER,
                "PDF",
                FontId::proportional(18.0),
                palette.text_muted,
            );
        }
    }

    let text_x = rect.left() + 10.0;
    let text_w = rect.width() - 20.0;
    let y = rect.top() + PREVIEW_HEIGHT + 4.0;
    paint_line(
        ui,
        pos2(text_x, y),
        text_w,
        &item.name,
        13.0,
        palette.text_primary,
    );
    paint_line(
        ui,
        pos2(text_x, y + 20.0),
        text_w,
        &item.folder,
        11.0,
        palette.text_muted,
    );
    let status = if item.exists {
        format!(
            "Page {} \u{2022} {}",
            item.page,
            relative_time(now, item.updated_at)
        )
    } else {
        "File not found".to_string()
    };
    paint_line(
        ui,
        pos2(text_x, y + 38.0),
        text_w,
        &status,
        11.0,
        palette.text_secondary,
    );

    let mut action = response
        .clicked()
        .then(|| RecentAction::Open(PathBuf::from(&item.key)));

    // Corner buttons are added after the card, so they win the click
    let button = |ui: &mut egui::Ui, slot: f32, name: &str, tip: &str| {
        let r = Rect::from_center_size(
            pos2(rect.right() - 18.0 - slot * 28.0, rect.top() + 18.0),
            vec2(24.0, 24.0),
        );
        let resp = ui
            .interact(r, id.with(name), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        ui.painter().rect(
            r,
            5.0,
            palette.bg_surface,
            Stroke::new(
                1.0_f32,
                if resp.hovered() {
                    Theme::ACCENT_PRIMARY
                } else {
                    palette.card_border
                },
            ),
            StrokeKind::Inside,
        );
        (r, resp)
    };
    if active {
        let (r, resp) = button(ui, 0.0, "remove", "Remove from recent");
        paint_close(ui.painter(), r, palette.text_primary);
        if resp.clicked() {
            action = Some(RecentAction::Remove(item.key.clone()));
        }
    }
    if active || item.pinned {
        let tip = if item.pinned { "Unpin" } else { "Pin to top" };
        let (r, resp) = button(ui, 1.0, "pin", tip);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            if item.pinned { "★" } else { "☆" },
            FontId::proportional(14.0),
            if item.pinned {
                Theme::ACCENT_HOVER
            } else {
                palette.text_primary
            },
        );
        if resp.clicked() {
            action = Some(RecentAction::TogglePin(item.key.clone()));
        }
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DocumentPosition;

    fn history(entries: &[(&str, u64, bool)]) -> ReadingHistory {
        let mut h = ReadingHistory::default();
        for &(path, updated_at, pinned) in entries {
            h.entries.insert(
                path.to_string(),
                DocumentPosition {
                    scroll_offset_y: 0.0,
                    current_page: 1,
                    zoom: 1.0,
                    rotation: 0,
                    updated_at,
                    pinned,
                },
            );
        }
        h
    }

    #[test]
    fn test_items_sorted_pinned_then_recent_and_searchable() {
        let items = build_items(&history(&[
            ("/a/old.pdf", 1, false),
            ("/a/new.pdf", 9, false),
            ("/b/pinned.pdf", 0, true),
        ]));
        let names: Vec<_> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["pinned.pdf", "new.pdf", "old.pdf"]);
        assert!(!items[0].exists);
        assert!(matches_query(&items[1], " NEW "));
        assert!(matches_query(&items[0], "/b"));
        assert!(!matches_query(&items[0], "new"));
    }

    #[test]
    fn test_relative_time() {
        assert_eq!(relative_time(100, 90), "Just now");
        assert_eq!(relative_time(7_200, 3_600), "1 hour ago");
        assert_eq!(relative_time(172_800, 0), "2 days ago");
        assert_eq!(relative_time(0, 500), "Just now");
    }

    #[test]
    fn test_star_glyphs_available() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let font = FontId::proportional(14.0);
            assert!(ctx.fonts(|f| f.has_glyph(&font, '★') && f.has_glyph(&font, '☆')));
        });
    }
}
