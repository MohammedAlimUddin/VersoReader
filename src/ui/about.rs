//! The About box: logo, version and who made the app.

use egui::{vec2, Color32, RichText, Sense, Stroke};

use crate::ui::icons::{paint_close, paint_verso_logo, render_icon_button};
use crate::ui::theme::{Theme, ThemePalette};

const REPOSITORY: &str = "https://github.com/MohammedAlimUddin/VersoReader";

/// Shows the About box. Returns true when it should close.
pub fn about_box(ctx: &egui::Context, palette: &ThemePalette) -> bool {
    let mut close = false;
    let frame = egui::Frame::NONE
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0_f32, palette.card_border))
        .corner_radius(14)
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if palette.is_dark { 150 } else { 50 }),
        })
        .inner_margin(egui::Margin::symmetric(28, 28));
    let modal = egui::Modal::new(egui::Id::new("verso_about_modal"))
        .backdrop_color(Color32::from_black_alpha(if palette.is_dark {
            150
        } else {
            80
        }))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(300.0);
            let corner = ui.max_rect().right_top() + vec2(4.0, -4.0);
            let text = |text: &str, size: f32, color: Color32| {
                egui::Label::new(RichText::new(text).size(size).color(color)).selectable(false)
            };
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let (logo, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                paint_verso_logo(ui.painter(), logo);
                ui.add_space(12.0);
                ui.add(text("Verso Reader", 22.0, palette.text_primary));
                ui.add(text(
                    concat!("Version ", env!("CARGO_PKG_VERSION")),
                    12.5,
                    palette.text_muted,
                ));
                ui.add_space(10.0);
                ui.add(text(
                    "Shudhu kajer jinish e ache, behuda kichu nai.",
                    13.0,
                    palette.text_secondary,
                ));
                ui.add_space(18.0);
                let (rule, _) = ui.allocate_exact_size(vec2(40.0, 1.0), Sense::hover());
                ui.painter().hline(
                    rule.x_range(),
                    rule.center().y,
                    Stroke::new(1.0_f32, palette.divider),
                );
                ui.add_space(18.0);
                ui.add(text("Created by", 12.0, palette.text_muted));
                ui.add(text("Mohammed Alim Uddin", 16.0, palette.text_primary));
                ui.add(text(
                    "Bangladesh University of Engineering\nand Technology (BUET)",
                    12.5,
                    palette.text_secondary,
                ));
                ui.add_space(20.0);
                if ui
                    .add(
                        egui::Label::new(
                            RichText::new("View on GitHub")
                                .size(13.0)
                                .color(Theme::ACCENT_HOVER),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    ctx.open_url(egui::OpenUrl::new_tab(REPOSITORY));
                }
                ui.add_space(4.0);
                ui.add(text(
                    "Built with Rust, egui and PDFium",
                    11.0,
                    palette.text_muted,
                ));
            });
            let mut corner_ui = ui.new_child(egui::UiBuilder::new().max_rect(
                egui::Rect::from_min_size(corner - vec2(20.0, 4.0), vec2(26.0, 26.0)),
            ));
            close = render_icon_button(
                &mut corner_ui,
                vec2(26.0, 26.0),
                false,
                true,
                "Close (Esc)",
                paint_close,
            )
            .clicked();
        });
    close || modal.should_close()
}
