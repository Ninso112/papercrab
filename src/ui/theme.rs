//! Ruhige, dunkle Oberfläche mit klaren Karten und einem leichten Akzent.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Stroke, Vec2, Visuals};

pub const BG: Color32 = Color32::from_rgb(10, 13, 20);
pub const SIDEBAR: Color32 = Color32::from_rgb(13, 17, 26);
pub const CARD: Color32 = Color32::from_rgb(20, 25, 36);
pub const CARD_HIGH: Color32 = Color32::from_rgb(26, 32, 46);
pub const INPUT: Color32 = Color32::from_rgb(14, 19, 28);
pub const BORDER: Color32 = Color32::from_rgb(42, 50, 66);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(31, 38, 52);
pub const TEXT: Color32 = Color32::from_rgb(241, 244, 250);
pub const MUTED: Color32 = Color32::from_rgb(151, 162, 181);
pub const FAINT: Color32 = Color32::from_rgb(103, 115, 136);
pub const ACCENT: Color32 = Color32::from_rgb(139, 157, 255);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(24, 31, 54);
pub const MINT: Color32 = Color32::from_rgb(101, 214, 196);
pub const MINT_DARK: Color32 = Color32::from_rgb(19, 48, 45);
pub const CORAL: Color32 = Color32::from_rgb(255, 143, 112);
pub const CORAL_DARK: Color32 = Color32::from_rgb(54, 31, 29);
pub const YELLOW: Color32 = Color32::from_rgb(241, 196, 104);

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.text_styles = [
        (egui::TextStyle::Heading, FontId::proportional(25.0)),
        (egui::TextStyle::Body, FontId::proportional(14.0)),
        (egui::TextStyle::Button, FontId::proportional(13.0)),
        (egui::TextStyle::Small, FontId::proportional(11.5)),
        (egui::TextStyle::Monospace, FontId::monospace(11.5)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(11.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.window_margin = Margin::same(16);
    style.visuals = visuals();
    ctx.set_style_of(egui::Theme::Dark, style);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Literal paths keep the font bundle self-contained.
    let entries = [
        (
            "NotoSans",
            &include_bytes!("../../assets/fonts/NotoSans-Regular.ttf")[..],
        ),
        (
            "NotoSansMedium",
            &include_bytes!("../../assets/fonts/NotoSans-Medium.ttf")[..],
        ),
        (
            "NotoSansSemiBold",
            &include_bytes!("../../assets/fonts/NotoSans-SemiBold.ttf")[..],
        ),
        (
            "NotoSansBold",
            &include_bytes!("../../assets/fonts/NotoSans-Bold.ttf")[..],
        ),
    ];
    for (name, data) in entries {
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(egui::FontData::from_owned(data.to_vec())),
        );
    }
    let proportional = fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .expect("default proportional family");
    for name in [
        "NotoSansBold",
        "NotoSansSemiBold",
        "NotoSansMedium",
        "NotoSans",
    ] {
        proportional.insert(0, name.to_owned());
    }
    let monospace = fonts
        .families
        .get_mut(&egui::FontFamily::Monospace)
        .expect("default monospace family");
    monospace.insert(0, "NotoSans".to_owned());
    ctx.set_fonts(fonts);
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = INPUT;
    v.faint_bg_color = Color32::from_rgb(17, 22, 32);
    v.selection.bg_fill = ACCENT_DARK;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    v.widgets.inactive.bg_fill = CARD_HIGH;
    v.widgets.inactive.weak_bg_fill = CARD_HIGH;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = Color32::from_rgb(34, 41, 58);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(34, 41, 58);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(66, 78, 103));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.active.bg_fill = ACCENT_DARK;
    v.widgets.active.weak_bg_fill = ACCENT_DARK;
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.open.bg_fill = CARD_HIGH;
    v.widgets.open.weak_bg_fill = CARD_HIGH;
    v.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .shadow(egui::epaint::Shadow {
            blur: 18,
            spread: 0,
            offset: [0, 5],
            color: Color32::from_black_alpha(45),
        })
}

pub fn soft_card() -> egui::Frame {
    egui::Frame::new()
        .fill(INPUT)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
}

pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(
        egui::RichText::new(text)
            .strong()
            .color(Color32::from_rgb(16, 20, 35)),
    )
    .fill(ACCENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(9))
    .min_size(Vec2::new(120.0, 36.0))
}

pub fn secondary(text: &str) -> egui::Button<'_> {
    egui::Button::new(text)
        .fill(CARD_HIGH)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(9))
        .min_size(Vec2::new(36.0, 34.0))
}

pub fn danger(text: &str) -> egui::Button<'_> {
    egui::Button::new(text)
        .fill(CORAL_DARK)
        .stroke(Stroke::new(1.0, Color32::from_rgb(92, 48, 43)))
        .corner_radius(CornerRadius::same(9))
        .min_size(Vec2::new(36.0, 34.0))
}

pub fn section_title(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    ui.label(egui::RichText::new(title).size(15.0).strong());
    if let Some(subtitle) = subtitle {
        ui.label(egui::RichText::new(subtitle).size(11.5).color(MUTED));
    }
}
