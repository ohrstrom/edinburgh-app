//! Level meters (dBFS): the peak as a bright bar, the RMS dimmed around it, peak hold as a line.

use edinburgh_app_core::meter::{FLOOR_DB, Meter, SCALE, position};
use egui::{Align2, FontId, Painter, Rect, Role, Sense, Ui, Visuals, WidgetInfo, pos2, vec2};

const HEIGHT: f32 = 40.0;
const BAR_HEIGHT: f32 = 11.0;
const CLIP_WIDTH: f32 = 8.0;
const VALUE_WIDTH: f32 = 32.0;
/// Where the colors change. Programmes should stay below -9 dBFS (permitted maximum level, EBU R68).
const WARM_DB: f32 = -9.0;
const HOT_DB: f32 = -3.0;

/// One channel in any size. It is vertical if the place is higher than wide.
pub fn bar(painter: &Painter, visuals: &Visuals, rect: Rect, meter: &Meter, side: usize) {
    let vertical = rect.height() > rect.width();
    // a part of the length, and of the thickness around its center
    let part = |from: f32, to: f32, thickness: f32| {
        if vertical {
            let y = |at: f32| rect.bottom() - at * rect.height();
            let half = rect.width() * thickness / 2.0;
            let x = rect.center().x;
            Rect::from_min_max(pos2(x - half, y(to)), pos2(x + half, y(from)))
        } else {
            let x = |at: f32| rect.left() + at * rect.width();
            let half = rect.height() * thickness / 2.0;
            let y = rect.center().y;
            Rect::from_min_max(pos2(x(from), y - half), pos2(x(to), y + half))
        }
    };
    painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);

    let zones = [
        (FLOOR_DB, WARM_DB, super::theme::live(visuals)),
        (WARM_DB, HOT_DB, visuals.warn_fg_color),
        (HOT_DB, 0.0, visuals.error_fg_color),
    ];
    for (level, thickness, strength) in [(meter.rms[side], 1.0, 0.35), (meter.peak[side], 0.5, 1.0)]
    {
        for (from, to, color) in zones {
            if level > from {
                let zone = part(position(from), position(level.min(to)), thickness);
                painter.rect_filled(zone, 0.0, color.gamma_multiply(strength));
            }
        }
    }

    let length = rect.width().max(rect.height());
    let line = |at: f32, width: f32| {
        let from = (at - width / length).max(0.0);
        part(from, from + width / length, 1.0)
    };
    for (_, at) in &SCALE[1..SCALE.len() - 1] {
        let color = visuals.panel_fill.gamma_multiply(0.5);
        painter.rect_filled(line(*at, 1.0), 0.0, color);
    }
    if meter.hold[side] > FLOOR_DB {
        let hold = line(position(meter.hold[side]), 2.0);
        painter.rect_filled(hold, 0.0, visuals.text_color());
    }
}

/// Stereo with scale, values and clip indicators. A click resets these.
pub fn show(ui: &mut Ui, meter: &mut Meter, width: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Level, reset clipping"));
    if response.clicked() {
        meter.clipped = [false; 2];
    }

    let visuals = ui.visuals();
    let weak = visuals.weak_text_color();
    let font = FontId::proportional(9.0);
    let painter = ui.painter_at(rect);
    let left = rect.left() + 12.0;
    let right = rect.right() - VALUE_WIDTH - CLIP_WIDTH - 3.0;

    let value = |db: f32| match db {
        db if db <= FLOOR_DB => "–".to_owned(),
        db => format!("{db:.1}"),
    };
    for (side, name) in ["L", "R"].into_iter().enumerate() {
        let top = rect.top() + 1.0 + side as f32 * (BAR_HEIGHT + 3.0);
        let place =
            |from: f32, to: f32| Rect::from_min_max(pos2(from, top), pos2(to, top + BAR_HEIGHT));
        let track = place(left, right);
        let y = track.center().y;
        painter.text(
            pos2(rect.left(), y),
            Align2::LEFT_CENTER,
            name,
            font.clone(),
            weak,
        );
        bar(&painter, visuals, track, meter, side);
        let color = if meter.clipped[side] {
            visuals.error_fg_color
        } else {
            visuals.extreme_bg_color
        };
        painter.rect_filled(place(right + 3.0, right + 3.0 + CLIP_WIDTH), 0.0, color);
        let hold = value(meter.hold[side]);
        let font = FontId::proportional(10.5);
        painter.text(
            pos2(rect.right(), y),
            Align2::RIGHT_CENTER,
            hold,
            font,
            weak,
        );
    }
    for (db, at) in SCALE {
        let position = pos2(left + at * (right - left), rect.bottom());
        painter.text(
            position,
            Align2::CENTER_BOTTOM,
            db.to_string(),
            font.clone(),
            weak,
        );
    }

    response.on_hover_text(format!(
        "Peak hold  L {}  R {} dBFS\nRMS  L {}  R {} dBFS\nBefore the volume control. Click to reset clipping.",
        value(meter.hold[0]),
        value(meter.hold[1]),
        value(meter.rms[0]),
        value(meter.rms[1])
    ));
}
