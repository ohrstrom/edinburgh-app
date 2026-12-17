//! Colors and spacing. Everything is set through the styles of egui, so its widgets can be used
//! as they are.

use egui::epaint::text::VariationCoords;
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak,
    Shadow, Stroke, Style, TextStyle, Theme, Visuals, vec2,
};

struct Palette {
    background: Color32,
    /// Cards, menus and tooltips.
    surface: Color32,
    /// Buttons, badges, text fields.
    control: Color32,
    hovered: Color32,
    border: Color32,
    /// Around buttons and fields.
    outline: Color32,
    text: Color32,
    weak: Color32,
    /// Main actions, selection.
    brand: Color32,
    /// Playing, or as it should be.
    live: Color32,
    /// Information, something under way.
    mark: Color32,
    warning: Color32,
    error: Color32,
}

const DARK: Palette = Palette {
    background: Color32::from_rgb(0x0a, 0x0d, 0x17),
    surface: Color32::from_rgb(0x12, 0x16, 0x24),
    control: Color32::from_rgb(0x1c, 0x21, 0x31),
    hovered: Color32::from_rgb(0x27, 0x2c, 0x3c),
    border: Color32::from_rgb(0x27, 0x2c, 0x3c),
    outline: Color32::from_rgb(0x36, 0x3c, 0x50),
    text: Color32::from_rgb(0xf3, 0xf4, 0xf6),
    weak: Color32::from_rgb(0x9a, 0xa1, 0xb0),
    brand: Color32::from_rgb(0x8b, 0x6c, 0xe8),
    live: Color32::from_rgb(0x19, 0xc0, 0x8f),
    mark: Color32::from_rgb(0x4f, 0xd6, 0xbb),
    warning: Color32::from_rgb(0xf0, 0xb4, 0x4c),
    error: Color32::from_rgb(0xff, 0x64, 0x67),
};

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(0xff, 0xff, 0xff),
    surface: Color32::from_rgb(0xf9, 0xfa, 0xfb),
    control: Color32::from_rgb(0xec, 0xee, 0xf1),
    hovered: Color32::from_rgb(0xd9, 0xdc, 0xe1),
    border: Color32::from_rgb(0xd9, 0xdc, 0xe1),
    outline: Color32::from_rgb(0xc3, 0xc7, 0xce),
    text: Color32::from_rgb(0x0a, 0x0d, 0x17),
    weak: Color32::from_rgb(0x6b, 0x72, 0x80),
    brand: Color32::from_rgb(0x7c, 0x5c, 0xdb),
    live: Color32::from_rgb(0x00, 0xa3, 0x72),
    mark: Color32::from_rgb(0x4f, 0xd6, 0xbb),
    warning: Color32::from_rgb(0xc7, 0x7d, 0x0a),
    error: Color32::from_rgb(0xe7, 0x00, 0x0b),
};

fn palette(visuals: &Visuals) -> &'static Palette {
    if visuals.dark_mode { &DARK } else { &LIGHT }
}

// The styles of egui have no place for these. The others: `hyperlink_color` is the brand color,
// `warn_fg_color` and `error_fg_color`. Audio signals are drawn with `text_color`.

pub fn live(visuals: &Visuals) -> Color32 {
    palette(visuals).live
}

pub fn mark(visuals: &Visuals) -> Color32 {
    palette(visuals).mark
}

pub fn outline(visuals: &Visuals) -> Color32 {
    palette(visuals).outline
}

/// Of cards, controls and menus.
pub const RADIUS: u8 = 0;

/// Variable: 300 to 900. SIL Open Font License, see `assets/fonts`.
const FIGTREE: &[u8] = include_bytes!("../../assets/fonts/Figtree-Variable.ttf");

/// The digits of Figtree with equal widths, so that numbers do not move when they change. They are
/// part of Figtree, but egui cannot select them (`tnum`): see `devsupport/fonts/tabular.py`.
const TABULAR: &[u8] = include_bytes!("../../assets/fonts/Figtree-Tabular.ttf");

/// For names and buttons. The `strong` of egui only changes the color.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// For titles.
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    // for symbols and other scripts
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, weight) in [
        (FontFamily::Proportional, 400.0),
        (semibold(), 600.0),
        (bold(), 700.0),
    ] {
        let name = format!("Figtree {weight}");
        let coords = VariationCoords::new([(*b"wght", weight)]);
        let data = FontData::from_static(FIGTREE).tweak(FontTweak {
            coords,
            ..Default::default()
        });
        fonts.font_data.insert(name.clone(), data.into());
        let mut stack = vec![name];
        // names and titles look better with the normal digits
        if family == FontFamily::Proportional {
            let digits = "Figtree Tabular".to_owned();
            let data = FontData::from_static(TABULAR).tweak(FontTweak {
                coords: VariationCoords::new([(*b"wght", weight)]),
                ..Default::default()
            });
            fonts.font_data.insert(digits.clone(), data.into());
            stack.insert(0, digits);
        }
        stack.extend(fallback.iter().cloned());
        fonts.families.insert(family, stack);
    }
    fonts
}

pub fn setup(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.style_mut_of(Theme::Dark, |style| apply(style, &DARK));
    ctx.style_mut_of(Theme::Light, |style| apply(style, &LIGHT));
}

fn apply(style: &mut Style, palette: &Palette) {
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(20.0, bold())),
        (TextStyle::Body, FontId::proportional(13.5)),
        (TextStyle::Button, FontId::new(13.0, semibold())),
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();

    let visuals = &mut style.visuals;
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface;
    visuals.window_stroke = Stroke::new(1.0, palette.border);
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    visuals.popup_shadow = Shadow::NONE;
    visuals.extreme_bg_color = palette.control;
    visuals.faint_bg_color = palette.surface;
    visuals.weak_text_color = Some(palette.weak);
    visuals.hyperlink_color = palette.brand;
    visuals.error_fg_color = palette.error;
    visuals.warn_fg_color = palette.warning;
    visuals.selection.bg_fill = palette.background.lerp_to_gamma(palette.brand, 0.3);
    visuals.selection.stroke = Stroke::new(1.0, palette.text);
    visuals.slider_trailing_fill = true;

    let widgets = &mut visuals.widgets;
    for (widget, fill, border) in [
        (&mut widgets.noninteractive, palette.surface, palette.border),
        (&mut widgets.inactive, palette.control, palette.outline),
        (&mut widgets.hovered, palette.hovered, palette.weak),
        (&mut widgets.active, palette.hovered, palette.brand),
        (&mut widgets.open, palette.control, palette.outline),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, border);
        widget.fg_stroke.color = palette.text;
        widget.corner_radius = CornerRadius::same(RADIUS);
        widget.expansion = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_have_the_same_width() {
        let ctx = Context::default();
        setup(&ctx);
        // fonts are available from the next frame on
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let width = |text: &str| {
                let font = FontId::proportional(11.5);
                let galley = ui
                    .painter()
                    .layout_no_wrap(text.into(), font, Color32::WHITE);
                galley.size().x
            };
            for digit in '0'..='9' {
                let text = String::from(digit).repeat(8);
                assert_eq!(width(&text), width("00000000"), "{digit}");
            }
        });
        output.textures_delta.clear();
    }
}
