//! Colours, type and sizes. Greys for everything that can be used, one green for what is chosen,
//! and strong colours only where they are data.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Vec2};
use std::sync::Arc;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Between the panels.
pub const G0: Color32 = rgb(0x131313);
pub const G1: Color32 = rgb(0x1d1d1d);
pub const G2: Color32 = rgb(0x262626);
pub const G3: Color32 = rgb(0x313131);
pub const G4: Color32 = rgb(0x3e3e3e);
pub const LINE: Color32 = rgb(0x2f2f2f);
pub const HOVER: Color32 = rgb(0x252525);
pub const POPUP: Color32 = rgb(0x2a2a2a);
pub const EDGE: Color32 = rgb(0x474747);
pub const INK: Color32 = rgb(0xe4e4e4);
pub const MID: Color32 = rgb(0xaeaeae);
pub const LOW: Color32 = rgb(0x949494);
pub const MINT: Color32 = rgb(0x7fe3bb);
/// Behind chosen rows.
pub const CHOSEN: Color32 = rgb(0x24453a);
pub const ON_CHOSEN: Color32 = rgb(0xcfeee0);
/// Behind the switch that is on, with `ON_LIGHT` as the colour of its text.
pub const LIGHT: Color32 = rgb(0xd9d9d9);
pub const ON_LIGHT: Color32 = rgb(0x161616);
pub const WARN: Color32 = rgb(0xf0b45a);
pub const BAD: Color32 = rgb(0xf0836e);

/// Colours of the lines in charts.
pub const REAL: Color32 = rgb(0xe8854f);
pub const RESIN_LINE: Color32 = rgb(0xe6dfd1);
pub const GREEN_LINE: Color32 = rgb(0x6fbfa4);
pub const GREY_LINE: Color32 = rgb(0x9d9d9d);

/// Low to high.
pub const STRESS: [u32; 6] = [0xe6dfd1, 0xf0bf8e, 0xe8854f, 0xcc4236, 0x8f1d38, 0x430c2c];
/// Thin to thick.
pub const WALLS: [u32; 6] = [0xdfe9e2, 0xa9d9c4, 0x6fbfa4, 0x3c9a83, 0x1f7061, 0x0e443d];

/// A colour as amounts of light, the way the graphics card counts.
pub fn light(hex: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| {
        let v = (hex >> s & 255) as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

pub const RESIN: u32 = 0xd9d1c2;
pub const CAP: u32 = 0xece5d8;
pub const BACK: u32 = 0x282828;
pub const PLATE: u32 = 0x3d3d3d;

/// A place between 0 and 1 on a scale of colours.
pub fn ramp(steps: &[u32; 6], t: f64) -> Color32 {
    let t = t.clamp(0.0, 1.0) * 5.0;
    let i = (t as usize).min(4);
    let f = t - i as f64;
    let c = |s: u32| {
        let v = |hex: u32| (hex >> s & 255) as f64;
        (v(steps[i]) * (1.0 - f) + v(steps[i + 1]) * f).round() as u8
    };
    Color32::from_rgb(c(16), c(8), c(0))
}

pub fn shade(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(20, 20, 20, alpha)
}

const MEDIUM: &str = "medium";

pub fn text() -> FontId {
    FontId::new(12.0, FontFamily::Proportional)
}

pub fn medium() -> FontId {
    FontId::new(12.0, FontFamily::Name(MEDIUM.into()))
}

pub fn mono() -> FontId {
    FontId::new(11.0, FontFamily::Monospace)
}

pub const ROW: f32 = 21.0;

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", include_bytes!("../assets/Inter-Regular.ttf"));
    add(MEDIUM, include_bytes!("../assets/Inter-Medium.ttf"));
    fonts.families.insert(FontFamily::Proportional, vec!["inter".into(), "Hack".into()]);
    fonts.families.insert(FontFamily::Name(MEDIUM.into()), vec![MEDIUM.into(), "inter".into(), "Hack".into()]);
    fonts.families.insert(FontFamily::Monospace, vec!["Hack".into(), "inter".into()]);
    fonts
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Body, text()),
            (TextStyle::Button, text()),
            (TextStyle::Monospace, mono()),
            (TextStyle::Heading, medium()),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = Vec2::ZERO;
        s.button_padding = Vec2::new(8.0, 1.0);
        s.interact_size = Vec2::new(20.0, 19.0);
        s.menu_margin = Margin::symmetric(0, 4);
        s.window_margin = Margin::same(0);
        s.scroll.bar_width = 8.0;
        s.scroll.floating = true;
        s.scroll.floating_width = 4.0;
        s.scroll.foreground_color = false;
        style.animation_time = 0.0;
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.4;
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.window_fill = POPUP;
        v.panel_fill = G0;
        v.extreme_bg_color = G0;
        v.faint_bg_color = G2;
        v.selection.bg_fill = Color32::from_rgb(0x2f, 0x5a, 0x4b);
        v.selection.stroke = Stroke::new(1.0, INK);
        v.window_stroke = Stroke::new(1.0, EDGE);
        v.window_shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(110) };
        v.popup_shadow = v.window_shadow;
        // A blinking cursor would wake the window twice a second.
        v.text_cursor.blink = false;
        v.text_cursor.stroke = Stroke::new(1.5, MINT);
        let round = CornerRadius::ZERO;
        v.window_corner_radius = round;
        v.menu_corner_radius = round;
        let w = &mut v.widgets;
        for (state, fill, line, ink) in [
            (&mut w.noninteractive, G1, LINE, MID),
            (&mut w.inactive, G3, LINE, INK),
            (&mut w.hovered, G4, EDGE, INK),
            (&mut w.active, G4, MINT, INK),
            (&mut w.open, G4, EDGE, INK),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.0, ink);
            state.corner_radius = round;
            state.expansion = 0.0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_begin_and_end_with_their_colours() {
        assert_eq!(ramp(&STRESS, -1.0), Color32::from_rgb(0xe6, 0xdf, 0xd1));
        assert_eq!(ramp(&STRESS, 2.0), Color32::from_rgb(0x43, 0x0c, 0x2c));
        assert_eq!(ramp(&WALLS, 0.2), Color32::from_rgb(0xa9, 0xd9, 0xc4));
    }
}
