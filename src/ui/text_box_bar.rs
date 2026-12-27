//! Small toolbar that floats next to the text box being edited or selected.

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke};

use crate::annotations::{AnnotationColor, PRESET_TEXT_COLORS};
use crate::ui::icons::{paint_trash, render_icon_button};
use crate::ui::theme::{Theme, ThemePalette};

const FONT_SIZES: [f32; 14] = [
    6.0, 8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0,
];
const BAR_SIZE: egui::Vec2 = vec2(384.0, 44.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAction {
    Edit,
    Done,
    Delete,
}

/// The next size up or down from `size`.
fn step_font_size(size: f32, up: bool) -> f32 {
    let next = if up {
        FONT_SIZES.iter().find(|s| **s > size + 0.1)
    } else {
        FONT_SIZES.iter().rev().find(|s| **s < size - 0.1)
    };
    next.copied().unwrap_or(size)
}

/// Shows the bar above `text_box`, or below it if there is no room, inside `bounds`.
pub fn text_box_bar(
    ctx: &egui::Context,
    text_box: Rect,
    bounds: Rect,
    editing: bool,
    font_size: &mut f32,
    color: &mut AnnotationColor,
) -> Option<BarAction> {
    let palette: ThemePalette = Theme::palette(ctx.style().visuals.dark_mode);
    let above = text_box.top() - BAR_SIZE.y - 14.0;
    let y = if above >= bounds.top() + 4.0 {
        above
    } else {
        (text_box.bottom() + 14.0).min(bounds.bottom() - BAR_SIZE.y - 4.0)
    };
    let max_x = (bounds.right() - BAR_SIZE.x - 14.0).max(bounds.left());
    let x = text_box.left().clamp(bounds.left(), max_x);

    let mut action = None;
    egui::Area::new(egui::Id::new("text_box_bar"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(10)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 3],
                    blur: 12,
                    spread: 0,
                    color: Color32::from_black_alpha(70),
                })
                .inner_margin(egui::Margin::symmetric(6, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let button = vec2(30.0, 32.0);
                        let glyph = |big: bool| {
                            move |p: &egui::Painter, r: Rect, c: Color32| {
                                let stroke = Stroke::new(1.6_f32, c);
                                let m = r.center();
                                p.hline(m.x - 5.0..=m.x + 5.0, m.y, stroke);
                                if big {
                                    p.vline(m.x, m.y - 5.0..=m.y + 5.0, stroke);
                                }
                            }
                        };
                        if render_icon_button(ui, button, false, true, "Smaller text", glyph(false))
                            .clicked()
                        {
                            *font_size = step_font_size(*font_size, false);
                        }
                        let (label, _) = ui.allocate_exact_size(vec2(42.0, 32.0), Sense::hover());
                        ui.painter().text(
                            label.center(),
                            Align2::CENTER_CENTER,
                            format!("{font_size:.0} pt"),
                            FontId::proportional(13.0),
                            palette.text_primary,
                        );
                        if render_icon_button(ui, button, false, true, "Larger text", glyph(true))
                            .clicked()
                        {
                            *font_size = step_font_size(*font_size, true);
                        }
                        ui.separator();
                        for preset in PRESET_TEXT_COLORS {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(24.0, 32.0), Sense::click());
                            let resp = resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Text color");
                            ui.painter().circle(
                                r.center(),
                                8.0,
                                Color32::from_rgb(preset.r, preset.g, preset.b),
                                Stroke::new(1.0_f32, Color32::from_gray(128)),
                            );
                            if *color == preset || resp.hovered() {
                                ui.painter().circle_stroke(
                                    r.center(),
                                    10.5,
                                    Stroke::new(
                                        1.8_f32,
                                        if *color == preset {
                                            Theme::ACCENT_HOVER
                                        } else {
                                            palette.border_subtle
                                        },
                                    ),
                                );
                            }
                            if resp.clicked() {
                                *color = preset;
                            }
                        }
                        ui.separator();
                        if render_icon_button(ui, button, false, true, "Delete", paint_trash)
                            .clicked()
                        {
                            action = Some(BarAction::Delete);
                        }
                        let (name, result) = if editing {
                            ("Done", BarAction::Done)
                        } else {
                            ("Edit", BarAction::Edit)
                        };
                        let (r, resp) = ui.allocate_exact_size(vec2(56.0, 30.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
                        });
                        let fill = if resp.hovered() {
                            Theme::ACCENT_HOVER
                        } else {
                            Theme::ACCENT_PRIMARY
                        };
                        ui.painter().rect_filled(r, 6.0, fill);
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            name,
                            FontId::proportional(13.0),
                            Color32::WHITE,
                        );
                        if resp.clicked() {
                            action = Some(result);
                        }
                    });
                });
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_step_font_size() {
        assert_eq!(step_font_size(16.0, true), 18.0);
        assert_eq!(step_font_size(16.0, false), 14.0);
        // Sizes read from other apps may fall between the steps
        assert_eq!(step_font_size(13.3, true), 14.0);
        assert_eq!(step_font_size(13.3, false), 12.0);
        assert_eq!(step_font_size(36.0, true), 36.0);
        assert_eq!(step_font_size(6.0, false), 6.0);
    }
}
