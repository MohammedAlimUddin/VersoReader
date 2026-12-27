//! Preferences page: categories on the left, their options on the right. Changes apply at once.

use egui::{pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Sense, Stroke, StrokeKind};

use crate::annotations::{
    AnnotationColor, PRESET_HIGHLIGHT_COLORS, PRESET_PEN_COLORS, PRESET_TEXT_COLORS,
};
use crate::settings::{Settings, ThemePreference};
use crate::ui::icons::render_adobe_button;
use crate::ui::theme::{Theme, ThemePalette};

const SIDEBAR_WIDTH: f32 = 208.0;
const CONTROL_WIDTH: f32 = 280.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Appearance,
    Startup,
    Scrolling,
    Annotations,
    Memory,
    About,
}

const CATEGORIES: [(Category, &str, &str); 6] = [
    (
        Category::Appearance,
        "Appearance",
        "Choose how Verso Reader looks.",
    ),
    (
        Category::Startup,
        "Startup",
        "What happens when you open the app or a document.",
    ),
    (
        Category::Scrolling,
        "Scrolling",
        "How far pages move when you scroll.",
    ),
    (
        Category::Annotations,
        "Annotations",
        "Starting colors and sizes for the drawing and text tools.",
    ),
    (
        Category::Memory,
        "Memory",
        "Balance speed against how much memory the app uses.",
    ),
    (Category::About, "About", "Version and updates."),
];

/// Copies the options of one category from the defaults.
fn reset_category(settings: &mut Settings, category: Category) {
    let d = Settings::default();
    match category {
        Category::Appearance => settings.theme = d.theme,
        Category::Startup => {
            settings.restore_session = d.restore_session;
            settings.remember_reading_position = d.remember_reading_position;
        }
        Category::Scrolling => {
            settings.touchpad_scroll_speed = d.touchpad_scroll_speed;
            settings.mouse_wheel_speed = d.mouse_wheel_speed;
        }
        Category::Annotations => {
            settings.highlighter_color = d.highlighter_color;
            settings.highlighter_thickness = d.highlighter_thickness;
            settings.pen_color = d.pen_color;
            settings.pen_thickness = d.pen_thickness;
            settings.text_color = d.text_color;
            settings.text_font_size = d.text_font_size;
        }
        Category::Memory => {
            settings.cache_size_mb = d.cache_size_mb;
            settings.inactivity_timeout_mins = d.inactivity_timeout_mins;
        }
        Category::About => settings.check_for_updates = d.check_for_updates,
    }
}

/// Draws the page and edits `settings` in place. Returns true if the About box was requested.
pub fn settings_page(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    palette: &ThemePalette,
    memory_mb: f32,
) -> bool {
    let state_id = egui::Id::new("settings_category");
    let mut category = ui
        .data(|d| d.get_temp::<Category>(state_id))
        .unwrap_or(Category::Appearance);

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
        side_ui.label(
            egui::RichText::new("Preferences")
                .size(18.0)
                .color(palette.text_primary),
        );
        side_ui.add_space(12.0);
        for (c, name, _) in CATEGORIES {
            let size = vec2(SIDEBAR_WIDTH - 24.0, 34.0);
            if category_button(&mut side_ui, size, name, category == c, palette) {
                category = c;
            }
        }
    }

    let width = (content.width() - 64.0).clamp(0.0, 720.0);
    let left = if has_sidebar {
        content.left() + 40.0
    } else {
        content.center().x - width / 2.0
    };
    let area = Rect::from_min_max(
        pos2(left, content.top()),
        pos2(content.right() - 4.0, content.bottom()),
    );
    let mut show_about = false;
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(area));
    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(width);
            ui.add_space(24.0);
            if !has_sidebar {
                ui.horizontal_wrapped(|ui| {
                    for (c, name, _) in CATEGORIES {
                        if category_button(ui, vec2(100.0, 32.0), name, category == c, palette) {
                            category = c;
                        }
                    }
                });
                ui.add_space(16.0);
            }
            let (_, name, about) = CATEGORIES
                .into_iter()
                .find(|(c, ..)| *c == category)
                .unwrap_or(CATEGORIES[0]);
            ui.label(
                egui::RichText::new(name)
                    .size(24.0)
                    .color(palette.text_primary),
            );
            ui.label(
                egui::RichText::new(about)
                    .size(13.0)
                    .color(palette.text_muted),
            );
            ui.add_space(14.0);
            line(ui, palette);
            show_about = category_options(ui, settings, category, palette, memory_mb);

            let mut defaults = settings.clone();
            reset_category(&mut defaults, category);
            if defaults != *settings {
                ui.add_space(18.0);
                if ui
                    .add(egui::Label::new(link_text("Restore defaults")).sense(Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Resets the options on this page")
                    .clicked()
                {
                    *settings = defaults;
                }
            }
            ui.add_space(32.0);
        });

    ui.data_mut(|d| d.insert_temp(state_id, category));
    show_about
}

fn category_options(
    ui: &mut egui::Ui,
    s: &mut Settings,
    category: Category,
    palette: &ThemePalette,
    memory_mb: f32,
) -> bool {
    let mut show_about = false;
    match category {
        Category::Appearance => {
            row(
                ui,
                palette,
                "Theme",
                "System follows your desktop's light or dark mode.",
                |ui| theme_picker(ui, &mut s.theme, palette),
            );
            row(
                ui,
                palette,
                "Recent documents",
                "How the New Tab page shows your files.",
                |ui| {
                    segments(
                        ui,
                        &mut s.recent_grid,
                        &[(false, "List"), (true, "Grid")],
                        palette,
                    );
                },
            );
        }
        Category::Startup => {
            row(
                ui,
                palette,
                "Reopen tabs",
                "Start with the documents you had open last time.",
                |ui| toggle(ui, &mut s.restore_session, "Reopen tabs", palette),
            );
            row(
                ui,
                palette,
                "Remember my page",
                "Open each document where you stopped reading.",
                |ui| {
                    toggle(
                        ui,
                        &mut s.remember_reading_position,
                        "Remember my page",
                        palette,
                    );
                },
            );
        }
        Category::Scrolling => {
            row(
                ui,
                palette,
                "Touchpad speed",
                "Two-finger scrolling.",
                |ui| {
                    slider(
                        ui,
                        &mut s.touchpad_scroll_speed,
                        1.0..=8.0,
                        0.5,
                        palette,
                        |v| format!("{v:.1}×"),
                    )
                },
            );
            row(
                ui,
                palette,
                "Mouse wheel speed",
                "One turn of the wheel.",
                |ui| {
                    slider(
                        ui,
                        &mut s.mouse_wheel_speed,
                        0.5..=4.0,
                        0.25,
                        palette,
                        |v| format!("{v:.2}×"),
                    )
                },
            );
        }
        Category::Annotations => {
            row(ui, palette, "Highlighter color", "", |ui| {
                swatches(
                    ui,
                    &mut s.highlighter_color,
                    &PRESET_HIGHLIGHT_COLORS,
                    palette,
                );
            });
            row(
                ui,
                palette,
                "Highlighter thickness",
                "Share of the line height that is covered.",
                |ui| {
                    slider(
                        ui,
                        &mut s.highlighter_thickness,
                        0.25..=1.0,
                        0.05,
                        palette,
                        |v| format!("{:.0}%", v * 100.0),
                    )
                },
            );
            row(ui, palette, "Pen color", "", |ui| {
                swatches(ui, &mut s.pen_color, &PRESET_PEN_COLORS, palette);
            });
            row(ui, palette, "Pen thickness", "", |ui| {
                slider(ui, &mut s.pen_thickness, 1.0..=12.0, 0.5, palette, |v| {
                    format!("{v:.1} pt")
                })
            });
            row(ui, palette, "Text color", "", |ui| {
                swatches(ui, &mut s.text_color, &PRESET_TEXT_COLORS, palette);
            });
            row(ui, palette, "Text size", "", |ui| {
                slider(ui, &mut s.text_font_size, 6.0..=36.0, 1.0, palette, |v| {
                    format!("{v:.0} pt")
                })
            });
        }
        Category::Memory => {
            row(
                ui,
                palette,
                "In use now",
                "All memory held by the app, including the PDF engine.",
                |ui| {
                    ui.label(
                        egui::RichText::new(format!("{memory_mb:.0} MB"))
                            .size(14.0)
                            .color(palette.text_primary),
                    );
                },
            );
            row(
                ui,
                palette,
                "Page cache limit",
                "Recently seen pages are kept ready. More makes scrolling back faster.",
                |ui| {
                    slider(ui, &mut s.cache_size_mb, 50..=500, 25.0, palette, |v| {
                        format!("{v} MB")
                    })
                },
            );
            row(
                ui,
                palette,
                "Put background tabs to sleep",
                "A sleeping tab gives its memory back and reopens at the same page.",
                |ui| {
                    slider(
                        ui,
                        &mut s.inactivity_timeout_mins,
                        0..=30,
                        1.0,
                        palette,
                        |v| match v {
                            0 => "Never".to_string(),
                            _ => format!("{v} min"),
                        },
                    )
                },
            );
        }
        Category::About => {
            row(
                ui,
                palette,
                concat!("Verso Reader ", env!("CARGO_PKG_VERSION")),
                "A fast, simple PDF reader for Linux.",
                |ui| {
                    show_about = render_adobe_button(ui, "About", true).clicked();
                },
            );
            row(
                ui,
                palette,
                "Tell me about new versions",
                "Asks GitHub for the latest version at startup. Nothing is installed by itself.",
                |ui| {
                    toggle(
                        ui,
                        &mut s.check_for_updates,
                        "Tell me about new versions",
                        palette,
                    )
                },
            );
        }
    }
    show_about
}

fn link_text(text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .size(13.0)
        .color(Theme::ACCENT_HOVER)
}

fn line(ui: &mut egui::Ui, palette: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, palette.border_subtle),
    );
}

/// One option: its name and explanation on the left, its control on the right.
fn row(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        let total = ui.available_width();
        let text_w = (total - CONTROL_WIDTH - 16.0).max(120.0);
        ui.vertical(|ui| {
            ui.set_width(text_w);
            ui.spacing_mut().item_spacing.y = 3.0;
            if description.is_empty() {
                // Lines the name up with its control
                ui.add_space(7.0);
            }
            ui.label(
                egui::RichText::new(title)
                    .size(14.0)
                    .color(palette.text_primary),
            );
            if !description.is_empty() {
                ui.label(
                    egui::RichText::new(description)
                        .size(12.0)
                        .color(palette.text_muted),
                );
            }
        });
        // Rows with the same kind of control need separate ids
        ui.push_id(title, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    });
    ui.add_space(14.0);
    line(ui, palette);
}

fn category_button(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    name: &str,
    selected: bool,
    palette: &ThemePalette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name));
    if selected || resp.hovered() || resp.has_focus() {
        ui.painter()
            .rect_filled(rect, Theme::RADIUS, palette.bg_panel_hover);
    }
    if selected {
        let bar = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(3.0, 16.0));
        ui.painter().rect_filled(bar, 1.5, Theme::ACCENT_PRIMARY);
    }
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14.0),
        if selected {
            palette.text_primary
        } else {
            palette.text_secondary
        },
    );
    resp.clicked()
}

fn toggle(ui: &mut egui::Ui, on: &mut bool, name: &str, palette: &ThemePalette) {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *on, name));
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let off = if palette.is_dark {
        Color32::from_rgb(90, 90, 96)
    } else {
        Color32::from_rgb(170, 175, 185)
    };
    ui.painter()
        .rect_filled(rect, 11.0, off.lerp_to_gamma(Theme::ACCENT_PRIMARY, t));
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            13.0,
            Stroke::new(1.5_f32, Theme::ACCENT_HOVER),
            StrokeKind::Outside,
        );
    }
}

/// A row of joined buttons, for a choice between a few options.
fn segments<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str)],
    palette: &ThemePalette,
) {
    let size = vec2(80.0, 30.0);
    let (rect, _) = ui.allocate_exact_size(
        vec2(size.x * options.len() as f32 + 4.0, size.y + 4.0),
        Sense::hover(),
    );
    ui.painter().rect(
        rect,
        8.0,
        palette.bg_panel,
        Stroke::new(1.0_f32, palette.border_subtle),
        StrokeKind::Inside,
    );
    for (i, (option, name)) in options.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(2.0 + i as f32 * size.x, 2.0), size);
        let resp = ui
            .interact(r, ui.id().with((*name, i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *value == *option;
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, *name)
        });
        if selected {
            ui.painter().rect_filled(r, 6.0, Theme::ACCENT_PRIMARY);
        } else if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(r, 6.0, palette.bg_panel_hover);
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(13.0),
            if selected {
                Color32::WHITE
            } else {
                palette.text_secondary
            },
        );
        if resp.clicked() {
            *value = *option;
        }
    }
}

fn theme_picker(ui: &mut egui::Ui, theme: &mut ThemePreference, palette: &ThemePalette) {
    segments(
        ui,
        theme,
        &[
            (ThemePreference::System, "System"),
            (ThemePreference::Light, "Light"),
            (ThemePreference::Dark, "Dark"),
        ],
        palette,
    );
}

fn slider<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    step: f64,
    palette: &ThemePalette,
    label: impl Fn(T) -> String,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(64.0, 22.0), Sense::hover());
    ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        label(*value),
        FontId::proportional(13.0),
        palette.text_secondary,
    );
    ui.spacing_mut().slider_width = 190.0;
    ui.spacing_mut().slider_rail_height = 4.0;
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = Theme::ACCENT_PRIMARY;
    let rail = if palette.is_dark {
        Color32::from_rgb(80, 80, 86)
    } else {
        Color32::from_rgb(200, 205, 213)
    };
    for w in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        w.bg_fill = rail;
        w.fg_stroke = Stroke::new(2.0_f32, Theme::ACCENT_PRIMARY);
    }
    ui.add(
        egui::Slider::new(value, range)
            .step_by(step)
            .show_value(false)
            .trailing_fill(true),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Round color buttons, six per line.
fn swatches(
    ui: &mut egui::Ui,
    value: &mut AnnotationColor,
    colors: &[AnnotationColor],
    palette: &ThemePalette,
) {
    let pitch = 32.0;
    let columns = colors.len().min(6);
    let rows = colors.len().div_ceil(6);
    let (rect, _) = ui.allocate_exact_size(
        vec2(columns as f32 * pitch, rows as f32 * pitch),
        Sense::hover(),
    );
    for (i, color) in colors.iter().enumerate() {
        let center = rect.min
            + vec2(
                ((i % 6) as f32 + 0.5) * pitch,
                ((i / 6) as f32 + 0.5) * pitch,
            );
        let hit = Rect::from_center_size(center, vec2(28.0, 28.0));
        let resp = ui
            .interact(hit, ui.id().with(("swatch", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle(
            center,
            10.0,
            Color32::from_rgb(color.r, color.g, color.b),
            Stroke::new(1.0_f32, Color32::from_gray(128)),
        );
        if *value == *color || resp.hovered() || resp.has_focus() {
            let ring = if *value == *color {
                Theme::ACCENT_HOVER
            } else {
                palette.border_subtle
            };
            ui.painter()
                .circle_stroke(center, 13.0, Stroke::new(2.0_f32, ring));
        }
        if resp.clicked() {
            *value = *color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reset_only_touches_its_category() {
        let mut s = Settings {
            theme: ThemePreference::Light,
            cache_size_mb: 400,
            pen_thickness: 9.0,
            ..Settings::default()
        };
        reset_category(&mut s, Category::Memory);
        assert_eq!(s.cache_size_mb, Settings::default().cache_size_mb);
        assert_eq!(s.theme, ThemePreference::Light);
        assert_eq!(s.pen_thickness, 9.0);
        for (c, ..) in CATEGORIES {
            reset_category(&mut s, c);
        }
        assert_eq!(s, Settings::default());
    }
}
