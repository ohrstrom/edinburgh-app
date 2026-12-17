//! Stereo level meter (dBFS): RMS as a solid bar, peak behind it, peak hold as a line.

use edinburgh_app_core::meter::{FLOOR_DB, Meter};
use egui::{Align2, FontId, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};

const SIZE: egui::Vec2 = vec2(300.0, 40.0);
const BAR_HEIGHT: f32 = 9.0;
const CLIP_WIDTH: f32 = 10.0;
/// From alignment level (-18 dBFS) and permitted maximum level (-9 dBFS), EBU R68.
const ZONES: [(f32, f32); 3] = [(FLOOR_DB, -18.0), (-18.0, -9.0), (-9.0, 0.0)];
const SCALE: [i8; 7] = [-60, -50, -40, -30, -18, -9, 0];

/// A click resets the clip indicators.
pub fn show(ui: &mut Ui, meter: &mut Meter) {
    let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Level, reset clipping"));
    if response.clicked() {
        meter.clipped = [false; 2];
    }

    let visuals = ui.visuals();
    let (track, weak) = (visuals.extreme_bg_color, visuals.weak_text_color());
    let error = visuals.error_fg_color;
    let colors = [super::theme::live(visuals), visuals.warn_fg_color, error];
    let font = FontId::proportional(9.0);
    let painter = ui.painter_at(rect);
    let bars = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.top() + 2.0),
        pos2(rect.right() - CLIP_WIDTH - 4.0, rect.bottom()),
    );
    let x = |db: f32| egui::remap_clamp(db, FLOOR_DB..=0.0, bars.x_range());

    for (side, name) in ["L", "R"].into_iter().enumerate() {
        let top = bars.top() + side as f32 * (BAR_HEIGHT + 3.0);
        let bar = |from: f32, to: f32| {
            Rect::from_min_max(pos2(x(from), top), pos2(x(to), top + BAR_HEIGHT))
        };
        let center = pos2(rect.left(), top + BAR_HEIGHT / 2.0);
        painter.text(center, Align2::LEFT_CENTER, name, font.clone(), weak);
        painter.rect_filled(bar(FLOOR_DB, 0.0), 0.0, track);
        for ((from, to), color) in ZONES.into_iter().zip(colors) {
            for (level, color) in [
                (meter.peak[side], color.gamma_multiply(0.45)),
                (meter.rms[side], color),
            ] {
                if level > from {
                    painter.rect_filled(bar(from, level.min(to)), 0.0, color);
                }
            }
            let hold = meter.hold[side];
            if hold > from && (hold <= to || to == 0.0) {
                let line = Rect::from_min_size(pos2(x(hold) - 2.0, top), vec2(2.0, BAR_HEIGHT));
                painter.rect_filled(line, 0.0, color);
            }
        }
        let clip = Rect::from_min_size(
            pos2(rect.right() - CLIP_WIDTH, top),
            vec2(CLIP_WIDTH, BAR_HEIGHT),
        );
        let clipped = meter.clipped[side];
        painter.rect_filled(clip, 2.0, if clipped { error } else { track });
    }

    for db in SCALE {
        // the outer ones must not leave the meter
        let (position, align) = match db {
            0 => (x(0.0), Align2::RIGHT_BOTTOM),
            -60 => (x(FLOOR_DB), Align2::LEFT_BOTTOM),
            db => (x(db.into()), Align2::CENTER_BOTTOM),
        };
        let position = pos2(position, rect.bottom());
        painter.text(position, align, db.to_string(), font.clone(), weak);
    }

    let value = |db: f32| {
        if db <= FLOOR_DB {
            "–".to_owned()
        } else {
            format!("{db:.1}")
        }
    };
    response.on_hover_text(format!(
        "Peak  L {}  R {} dBFS\nRMS  L {}  R {} dBFS\nBefore the volume control. Click to reset clipping.",
        value(meter.hold[0]),
        value(meter.hold[1]),
        value(meter.rms[0]),
        value(meter.rms[1])
    ));
}
