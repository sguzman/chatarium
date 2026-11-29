//! Chatarium's shared visual language: quiet graphite surfaces, warm orange
//! focus, restrained state colors, and consistent spacing.
use eframe::egui::{self, Color32, Context, Stroke};

pub(crate) fn canvas() -> Color32 {
    Color32::from_rgb(15, 17, 20)
}

pub(crate) fn sidebar() -> Color32 {
    Color32::from_rgb(23, 25, 30)
}

pub(crate) fn surface() -> Color32 {
    Color32::from_rgb(27, 29, 34)
}

pub(crate) fn raised() -> Color32 {
    Color32::from_rgb(34, 37, 43)
}

pub(crate) fn hover() -> Color32 {
    Color32::from_rgb(43, 46, 53)
}

pub(crate) fn border() -> Color32 {
    Color32::from_rgb(52, 56, 64)
}

pub(crate) fn text() -> Color32 {
    Color32::from_rgb(235, 237, 241)
}

pub(crate) fn muted() -> Color32 {
    Color32::from_rgb(151, 158, 168)
}

pub(crate) fn info() -> Color32 {
    Color32::from_rgb(151, 174, 199)
}

pub(crate) fn accent() -> Color32 {
    Color32::from_rgb(210, 126, 67)
}

pub(crate) fn accent_bright() -> Color32 {
    Color32::from_rgb(239, 163, 103)
}

pub(crate) fn accent_dim() -> Color32 {
    Color32::from_rgb(57, 39, 29)
}

pub(crate) fn success() -> Color32 {
    Color32::from_rgb(126, 195, 153)
}

pub(crate) fn success_surface() -> Color32 {
    Color32::from_rgb(29, 48, 39)
}

pub(crate) fn warning() -> Color32 {
    Color32::from_rgb(222, 177, 105)
}

pub(crate) fn warning_surface() -> Color32 {
    Color32::from_rgb(54, 43, 29)
}

pub(crate) fn danger() -> Color32 {
    Color32::from_rgb(225, 128, 128)
}

pub(crate) fn danger_surface() -> Color32 {
    Color32::from_rgb(55, 35, 38)
}

pub(crate) fn info_surface() -> Color32 {
    Color32::from_rgb(34, 42, 53)
}

pub(crate) fn install(ctx: &Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = surface();
    visuals.window_fill = raised();
    visuals.extreme_bg_color = canvas();
    visuals.faint_bg_color = sidebar();
    visuals.code_bg_color = canvas();
    visuals.text_edit_bg_color = Some(raised());
    visuals.hyperlink_color = accent_bright();
    visuals.warn_fg_color = warning();
    visuals.error_fg_color = danger();
    visuals.selection.bg_fill = accent_dim();
    visuals.selection.stroke = Stroke::new(1.0_f32, accent_bright());
    visuals.window_stroke = Stroke::new(1.0_f32, border());

    visuals.widgets.noninteractive.bg_fill = surface();
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, muted());
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = raised();
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border());
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text());
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = hover();
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent());
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, text());
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(7);

    visuals.widgets.active.bg_fill = accent_dim();
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent_bright());
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, text());
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(7);

    visuals.widgets.open.bg_fill = surface();
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, border());
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, text());
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(7);
    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(13.0, 8.0);
        style.spacing.interact_size = egui::vec2(40.0, 32.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_separates_surfaces_and_keeps_warm_focus() {
        assert_ne!(canvas(), sidebar());
        assert_ne!(sidebar(), raised());
        assert_ne!(accent(), border());
        assert_ne!(accent_dim(), canvas());
        let context = Context::default();
        install(&context);
        assert_eq!(context.style().spacing.item_spacing, egui::vec2(10.0, 9.0));
    }
}
