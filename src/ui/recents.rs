//! New Tab page: recent and starred documents, laid out like Adobe Acrobat's home screen.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};
use lru::LruCache;

use crate::settings::ReadingHistory;
use crate::ui::icons::{paint_close, paint_search, render_adobe_button};
use crate::ui::theme::{Theme, ThemePalette};

const CARD_SIZE: egui::Vec2 = vec2(172.0, 248.0);
const PREVIEW_HEIGHT: f32 = 168.0;
const CARD_GAP: f32 = 16.0;
/// Previews kept in memory, about 0.2 MB each.
const MAX_PREVIEWS: usize = 64;
/// Documents listed under Recent. Older ones are still found by searching.
const MAX_RECENT: usize = 10;
const ROW_HEIGHT: f32 = 58.0;
const SIDEBAR_WIDTH: f32 = 208.0;
const MAX_CONTENT_WIDTH: f32 = 1120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Recent,
    Starred,
}

pub enum RecentAction {
    Open(PathBuf),
    OpenDialog,
    TogglePin(String),
    Remove(String),
    /// Show documents as a grid of cards instead of a list
    SetGrid(bool),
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
    pub size: u64,
}

enum Preview {
    Requested,
    Ready(egui::TextureHandle),
    Unavailable,
}

pub struct RecentDocs {
    pub query: String,
    view: View,
    items: Vec<RecentItem>,
    refreshed: Option<Instant>,
    previews: LruCache<String, Preview>,
}

impl Default for RecentDocs {
    fn default() -> Self {
        Self {
            query: String::new(),
            view: View::Recent,
            items: Vec::new(),
            refreshed: None,
            previews: LruCache::new(NonZeroUsize::new(MAX_PREVIEWS).expect("non-zero")),
        }
    }
}

/// Lists history entries, most recently read first.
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
            let metadata = std::fs::metadata(path).ok().filter(|m| m.is_file());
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
                exists: metadata.is_some(),
                size: metadata.map_or(0, |m| m.len()),
            }
        })
        .collect();
    items.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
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

/// Picks the documents listed in a view, in order.
fn visible_items<'a>(items: &'a [RecentItem], view: View, query: &str) -> Vec<&'a RecentItem> {
    let limit = match view {
        View::Recent => MAX_RECENT,
        View::Starred => usize::MAX,
    };
    items
        .iter()
        .filter(|i| (view == View::Recent || i.pinned) && matches_query(i, query))
        .take(limit)
        .collect()
}

fn format_size(bytes: u64) -> String {
    match bytes {
        0..=1_023 => format!("{bytes} B"),
        1_024..=1_048_575 => format!("{} KB", bytes / 1_024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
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
                    // List rows show the preview much smaller than it was rendered
                    egui::TextureOptions {
                        mipmap_mode: Some(egui::TextureFilter::Linear),
                        ..egui::TextureOptions::LINEAR
                    },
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
        grid: bool,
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
        let full = ui.available_rect_before_wrap();
        let has_sidebar = full.width() >= 760.0;
        let mut content = full;
        if has_sidebar {
            let side = Rect::from_min_size(full.min, vec2(SIDEBAR_WIDTH, full.height()));
            content.min.x = side.right();
            ui.painter().rect_filled(side, 0.0, palette.bg_panel);
            ui.painter().vline(
                side.right(),
                side.y_range(),
                Stroke::new(1.0_f32, palette.border_subtle),
            );
            let mut side_ui =
                ui.new_child(egui::UiBuilder::new().max_rect(side.shrink2(vec2(12.0, 24.0))));
            if open_button(&mut side_ui).clicked() {
                action = Some(RecentAction::OpenDialog);
            }
            side_ui.add_space(16.0);
            self.view_buttons(&mut side_ui, palette, SIDEBAR_WIDTH - 24.0);
        }

        let width = (content.width() - 64.0).clamp(0.0, MAX_CONTENT_WIDTH);
        let column = Rect::from_min_max(
            pos2(content.center().x - width / 2.0, content.top() + 24.0),
            pos2(content.center().x + width / 2.0, content.bottom()),
        );
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(column));

        if !has_sidebar {
            ui.horizontal(|ui| {
                if open_button(ui).clicked() {
                    action = Some(RecentAction::OpenDialog);
                }
                self.view_buttons(ui, palette, 96.0);
            });
            ui.add_space(12.0);
        }

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(match self.view {
                    View::Recent => "Recent",
                    View::Starred => "Starred",
                })
                .size(24.0)
                .strong()
                .color(palette.text_primary),
            );
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if view_toggle(ui, palette, true, grid).clicked() {
                        action = Some(RecentAction::SetGrid(true));
                    }
                    if view_toggle(ui, palette, false, !grid).clicked() {
                        action = Some(RecentAction::SetGrid(false));
                    }
                    ui.add_space(8.0);
                    let width = ui.available_width().min(260.0);
                    if width > 100.0 {
                        ui.visuals_mut().widgets.inactive.bg_stroke =
                            Stroke::new(1.0_f32, palette.border_subtle);
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut self.query)
                                .hint_text("Search documents")
                                .margin(egui::Margin {
                                    left: 30,
                                    right: 8,
                                    top: 7,
                                    bottom: 7,
                                })
                                .desired_width(width - 38.0),
                        );
                        let icon = Rect::from_center_size(
                            pos2(field.rect.left() - 14.0, field.rect.center().y),
                            vec2(16.0, 16.0),
                        );
                        paint_search(ui.painter(), icon, palette.text_muted);
                    }
                },
            );
        });
        ui.add_space(12.0);

        let shown = visible_items(&self.items, self.view, &self.query);
        if shown.is_empty() {
            let (title, hint) = if !self.query.trim().is_empty() {
                ("No results", "No document matches your search.")
            } else if self.view == View::Starred {
                (
                    "No starred documents",
                    "Click the star next to a document to keep it here.",
                )
            } else {
                (
                    "No recent documents",
                    "Documents you open will appear here so you can continue later.",
                )
            };
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(
                    egui::RichText::new(title)
                        .size(18.0)
                        .color(palette.text_primary),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new(hint).color(palette.text_muted));
                if self.items.is_empty() {
                    ui.add_space(18.0);
                    if render_adobe_button(ui, "Open file", true).clicked() {
                        action = Some(RecentAction::OpenDialog);
                    }
                }
            });
            return action;
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if !grid {
            list_header(ui, palette);
        }
        let pitch = CARD_SIZE + egui::Vec2::splat(CARD_GAP);
        let columns = (((width + CARD_GAP) / pitch.x).floor() as usize).max(1);
        let height = if grid {
            shown.len().div_ceil(columns) as f32 * pitch.y
        } else {
            shown.len() as f32 * ROW_HEIGHT
        };
        let previews = &mut self.previews;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(width, height + 16.0), Sense::hover());
                for (i, item) in shown.iter().enumerate() {
                    let rect = if grid {
                        let cell = vec2((i % columns) as f32, (i / columns) as f32);
                        Rect::from_min_size(area.min + cell * pitch, CARD_SIZE)
                    } else {
                        Rect::from_min_size(
                            area.min + vec2(0.0, i as f32 * ROW_HEIGHT),
                            vec2(width, ROW_HEIGHT),
                        )
                    };
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    if item.exists && previews.get(&item.key).is_none() {
                        previews.put(item.key.clone(), Preview::Requested);
                        request_preview(&item.key);
                    }
                    let preview = previews.peek(&item.key);
                    let clicked = if grid {
                        card(ui, rect, item, preview, now, palette)
                    } else {
                        row(ui, rect, item, preview, now, palette)
                    };
                    action = clicked.or(action.take());
                }
            });
        action
    }

    /// Recent and Starred buttons, stacked in the sidebar or side by side in a narrow window.
    fn view_buttons(&mut self, ui: &mut egui::Ui, palette: &ThemePalette, width: f32) {
        for (view, name) in [(View::Recent, "Recent"), (View::Starred, "Starred")] {
            let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, self.view == view, name)
            });
            let selected = self.view == view;
            if selected || resp.hovered() || resp.has_focus() {
                ui.painter()
                    .rect_filled(rect, Theme::RADIUS, palette.bg_panel_hover);
            }
            let color = if selected {
                palette.text_primary
            } else {
                palette.text_secondary
            };
            let center = pos2(rect.left() + 20.0, rect.center().y);
            match view {
                View::Recent => {
                    let stroke = Stroke::new(1.4_f32, color);
                    ui.painter().circle_stroke(center, 7.0, stroke);
                    ui.painter()
                        .line_segment([center, center - vec2(0.0, 4.5)], stroke);
                    ui.painter()
                        .line_segment([center, center + vec2(3.5, 1.5)], stroke);
                }
                View::Starred => {
                    ui.painter().text(
                        center,
                        Align2::CENTER_CENTER,
                        "☆",
                        FontId::proportional(18.0),
                        color,
                    );
                }
            }
            ui.painter().text(
                pos2(rect.left() + 38.0, rect.center().y),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(14.0),
                color,
            );
            if resp.clicked() {
                self.view = view;
            }
        }
    }
}

/// Filled, pill-shaped main button.
fn open_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(112.0, 34.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open one or more PDFs (Ctrl+O)");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Open file"));
    let fill = if resp.hovered() || resp.has_focus() {
        Theme::ACCENT_HOVER
    } else {
        Theme::ACCENT_PRIMARY
    };
    ui.painter().rect_filled(rect, 17.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Open file",
        FontId::proportional(14.0),
        Color32::WHITE,
    );
    resp
}

fn view_toggle(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    grid: bool,
    selected: bool,
) -> egui::Response {
    let name = if grid { "Grid view" } else { "List view" };
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name));
    if selected || resp.hovered() || resp.has_focus() {
        ui.painter()
            .rect_filled(rect, Theme::RADIUS, palette.bg_panel_hover);
    }
    let color = if selected {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let c = rect.center();
    if grid {
        for offset in [
            vec2(-4.0, -4.0),
            vec2(4.0, -4.0),
            vec2(-4.0, 4.0),
            vec2(4.0, 4.0),
        ] {
            let square = Rect::from_center_size(c + offset, vec2(5.0, 5.0));
            ui.painter().rect_filled(square, 1.0, color);
        }
    } else {
        for y in [-5.0, 0.0, 5.0] {
            let stroke = Stroke::new(1.6_f32, color);
            ui.painter().hline(c.x - 7.0..=c.x + 7.0, c.y + y, stroke);
        }
    }
    resp
}

/// Left edges of the list columns. Columns that do not fit are left out.
struct Columns {
    name_right: f32,
    opened: Option<f32>,
    page: Option<f32>,
    size: Option<f32>,
}

fn list_columns(rect: Rect) -> Columns {
    // Space for the star and remove buttons
    let end = rect.right() - 80.0;
    let wide = rect.width() >= 640.0;
    let opened = (rect.width() >= 460.0).then_some(if wide { end - 320.0 } else { end - 120.0 });
    Columns {
        name_right: opened.unwrap_or(end) - 16.0,
        opened,
        page: wide.then_some(end - 180.0),
        size: wide.then_some(end - 90.0),
    }
}

fn list_header(ui: &mut egui::Ui, palette: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let columns = list_columns(rect);
    for (x, name) in [
        (Some(rect.left() + 12.0), "Name"),
        (columns.opened, "Opened"),
        (columns.page, "Page"),
        (columns.size, "Size"),
    ] {
        if let Some(x) = x {
            ui.painter().text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(12.0),
                palette.text_muted,
            );
        }
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1.0_f32, palette.border_subtle),
    );
}

/// Makes a whole row or card clickable. Returns its response and whether to highlight it.
fn item_response(ui: &egui::Ui, rect: Rect, item: &RecentItem) -> (egui::Response, bool) {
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
    let active = ui.rect_contains_pointer(rect) || response.has_focus();
    (response, active)
}

/// Paints the first page, or a plain sheet, centered in `frame`.
fn paint_preview(
    painter: &egui::Painter,
    frame: Rect,
    item: &RecentItem,
    preview: Option<&Preview>,
    palette: &ThemePalette,
) {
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
        return;
    }
    let page = Rect::from_center_size(
        frame.center(),
        vec2((frame.height() * 0.7).min(frame.width()), frame.height()),
    );
    painter.rect_filled(page, 3.0, palette.bg_elevated);
    // No text while a preview is on its way, so the page does not flicker
    if !matches!(preview, Some(Preview::Requested)) {
        painter.text(
            page.center(),
            Align2::CENTER_CENTER,
            "PDF",
            FontId::proportional((page.width() * 0.18).max(10.0)),
            palette.text_muted,
        );
    }
}

/// Star and remove buttons. Call after `item_response`, so they win the click.
fn item_buttons(
    ui: &egui::Ui,
    centers: [egui::Pos2; 2],
    item: &RecentItem,
    active: bool,
    palette: &ThemePalette,
) -> Option<RecentAction> {
    let id = ui.id().with(("recent", &item.key));
    let button = |center: egui::Pos2, name: &str, tip: &str| {
        let r = Rect::from_center_size(center, vec2(26.0, 26.0));
        let resp = ui
            .interact(r, id.with(name), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
        let stroke = if resp.hovered() || resp.has_focus() {
            Stroke::new(1.0_f32, Theme::ACCENT_PRIMARY)
        } else {
            Stroke::NONE
        };
        ui.painter()
            .rect(r, 5.0, palette.bg_surface, stroke, StrokeKind::Inside);
        (r, resp)
    };
    let mut action = None;
    if active || item.pinned {
        let tip = if item.pinned {
            "Remove from Starred"
        } else {
            "Add to Starred"
        };
        let (r, resp) = button(centers[0], "pin", tip);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            if item.pinned { "★" } else { "☆" },
            FontId::proportional(15.0),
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
    if active {
        let (r, resp) = button(centers[1], "remove", "Remove from list");
        paint_close(ui.painter(), r, palette.text_primary);
        if resp.clicked() {
            action = Some(RecentAction::Remove(item.key.clone()));
        }
    }
    action
}

fn row(
    ui: &mut egui::Ui,
    rect: Rect,
    item: &RecentItem,
    preview: Option<&Preview>,
    now: u64,
    palette: &ThemePalette,
) -> Option<RecentAction> {
    let (response, active) = item_response(ui, rect, item);
    if active {
        ui.painter()
            .rect_filled(rect, Theme::RADIUS, palette.bg_panel_hover);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            Theme::RADIUS,
            Stroke::new(1.0_f32, Theme::ACCENT_PRIMARY),
            StrokeKind::Inside,
        );
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1.0_f32, palette.border_subtle),
    );

    let frame = Rect::from_min_size(rect.min + vec2(12.0, 7.0), vec2(34.0, ROW_HEIGHT - 14.0));
    paint_preview(ui.painter(), frame, item, preview, palette);

    let columns = list_columns(rect);
    let text_x = frame.right() + 14.0;
    let text_w = (columns.name_right - text_x).max(0.0);
    let line = |x: f32, y: f32, width: f32, text: &str, size: f32, color: Color32| {
        paint_line(ui, pos2(x, rect.top() + y), width, text, size, color);
    };
    line(text_x, 11.0, text_w, &item.name, 14.0, palette.text_primary);
    line(text_x, 32.0, text_w, &item.folder, 12.0, palette.text_muted);
    if let Some(x) = columns.opened {
        let opened = if item.exists {
            relative_time(now, item.updated_at)
        } else {
            "File not found".to_string()
        };
        line(x, 21.0, 120.0, &opened, 13.0, palette.text_secondary);
    }
    if item.exists {
        if let Some(x) = columns.page {
            let page = item.page.to_string();
            line(x, 21.0, 80.0, &page, 13.0, palette.text_secondary);
        }
        if let Some(x) = columns.size {
            let size = format_size(item.size);
            line(x, 21.0, 84.0, &size, 13.0, palette.text_secondary);
        }
    }

    let y = rect.center().y;
    let centers = [pos2(rect.right() - 54.0, y), pos2(rect.right() - 22.0, y)];
    item_buttons(ui, centers, item, active, palette).or_else(|| {
        response
            .clicked()
            .then(|| RecentAction::Open(PathBuf::from(&item.key)))
    })
}

fn card(
    ui: &mut egui::Ui,
    rect: Rect,
    item: &RecentItem,
    preview: Option<&Preview>,
    now: u64,
    palette: &ThemePalette,
) -> Option<RecentAction> {
    let (response, active) = item_response(ui, rect, item);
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
    paint_preview(&painter, frame, item, preview, palette);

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

    let y = rect.top() + 18.0;
    let centers = [pos2(rect.right() - 48.0, y), pos2(rect.right() - 18.0, y)];
    item_buttons(ui, centers, item, active, palette).or_else(|| {
        response
            .clicked()
            .then(|| RecentAction::Open(PathBuf::from(&item.key)))
    })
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
    fn test_items_sorted_by_time_and_searchable() {
        let items = build_items(&history(&[
            ("/a/old.pdf", 1, false),
            ("/a/new.pdf", 9, false),
            ("/b/starred.pdf", 0, true),
        ]));
        let names: Vec<_> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["new.pdf", "old.pdf", "starred.pdf"]);
        assert!(!items[0].exists);
        assert!(matches_query(&items[0], " NEW "));
        assert!(matches_query(&items[2], "/b"));
        assert!(!matches_query(&items[2], "new"));
    }

    #[test]
    fn test_recent_is_limited_but_search_and_starred_are_not_lost() {
        let mut h = history(&[("/a/very-old.pdf", 1, true)]);
        for i in 0..100 {
            let path = format!("/a/book-{i}.pdf");
            h.entries
                .extend(history(&[(path.as_str(), 100 + i, false)]).entries);
        }
        let items = build_items(&h);
        let recent = visible_items(&items, View::Recent, "");
        assert_eq!(recent.len(), 10);
        assert_eq!(recent[0].name, "book-99.pdf");
        assert_eq!(recent[9].name, "book-90.pdf");
        let found = visible_items(&items, View::Recent, "book-3.pdf");
        assert_eq!(found.len(), 1);
        let starred = visible_items(&items, View::Starred, "");
        assert_eq!(starred.len(), 1);
        assert_eq!(starred[0].name, "very-old.pdf");
    }

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(500), "500 B");
        assert_eq!(format_size(2_048), "2 KB");
        assert_eq!(format_size(5_767_168), "5.5 MB");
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
