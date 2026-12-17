//! Loudness, stereo image, spectrum and spectrogram of the audio being played.

use std::collections::VecDeque;
use std::time::Instant;

use egui::{
    Align2, Color32, ColorImage, FontId, Mesh, Painter, Rect, RichText, ScrollArea, Sense, Shape,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};

use edinburgh_app_core::analysis::{Analysis, BANDS, LINES, RATE, band_frequency};
use edinburgh_app_core::backend::Command;
use edinburgh_app_core::model::State;

use super::View;
use super::widgets::card;

/// Columns of the spectrogram: 30 s.
const COLUMNS: usize = 30 * RATE;
/// Nominal centre frequencies of the octaves.
const OCTAVES: [&str; 10] = [
    "31.5", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];
/// Position of the first one in bands, and the distance.
const OCTAVE_BANDS: (f32, f32) = (10.0, 12.0);
const MIN_DB: f32 = -80.0;
const BAND_DECAY_DB: f32 = 40.0 / RATE as f32;
const HOLD_DECAY_DB: f32 = 6.0 / RATE as f32;
/// EBU R128
const TARGET_LUFS: f32 = -23.0;
const MAX_TRUE_PEAK: f32 = -1.0;

pub struct AudioView {
    latest: Option<Analysis>,
    bands: [f32; BANDS],
    hold: [f32; BANDS],
    /// Columns from old to new, each from high to low frequencies.
    columns: VecDeque<Vec<Color32>>,
    changed: bool,
    texture: Option<TextureHandle>,
}

impl Default for AudioView {
    fn default() -> Self {
        Self {
            latest: None,
            bands: [MIN_DB; BANDS],
            hold: [MIN_DB; BANDS],
            columns: VecDeque::new(),
            changed: false,
            texture: None,
        }
    }
}

impl AudioView {
    /// Take the results of the audio heard since the last call.
    pub fn update(&mut self, results: &mut VecDeque<(Instant, Analysis)>) {
        let now = Instant::now();
        while results.front().is_some_and(|(at, _)| *at <= now) {
            let Some((_, analysis)) = results.pop_front() else {
                break;
            };
            for (n, level) in analysis.bands.iter().enumerate() {
                self.bands[n] = level.max(self.bands[n] - BAND_DECAY_DB);
                self.hold[n] = self.bands[n].max(self.hold[n] - HOLD_DECAY_DB);
            }
            if self.columns.len() == COLUMNS {
                self.columns.pop_front();
            }
            let column = analysis.lines.iter().rev().map(|db| heat(*db));
            self.columns.push_back(column.collect());
            self.changed = true;
            self.latest = Some(analysis);
        }
    }

    fn texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
        let changed = std::mem::take(&mut self.changed);
        let columns = &self.columns;
        let image = || {
            // the newest column is at the right
            let first = COLUMNS - columns.len();
            let mut image = ColorImage::filled([COLUMNS, LINES], heat(f32::MIN));
            for (n, column) in columns.iter().enumerate() {
                for (y, color) in column.iter().enumerate() {
                    image[(first + n, y)] = *color;
                }
            }
            image
        };
        let options = TextureOptions::LINEAR;
        let texture = self
            .texture
            .get_or_insert_with(|| ctx.load_texture("spectrogram", image(), options));
        if changed {
            texture.set(image(), options);
        }
        texture
    }
}

/// Background over the brand color to white.
fn heat(db: f32) -> Color32 {
    const COLORS: [[f32; 3]; 6] = [
        [10.0, 13.0, 23.0],
        [38.0, 29.0, 84.0],
        [92.0, 64.0, 178.0],
        [139.0, 108.0, 232.0],
        [200.0, 184.0, 248.0],
        [255.0, 255.0, 255.0],
    ];
    let position = egui::remap_clamp(db, -95.0..=-15.0, 0.0..=COLORS.len() as f32 - 1.001);
    let (n, part) = (position as usize, position.fract());
    let [r, g, b] =
        [0, 1, 2].map(|c| egui::lerp(COLORS[n][c]..=COLORS[n + 1][c], part).round() as u8);
    Color32::from_rgb(r, g, b)
}

pub fn show(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    let Some(analysis) = view.audio.latest.clone() else {
        let hint = if state.heard().is_some() {
            "waiting for audio…"
        } else {
            "Play a service to analyse its audio."
        };
        ui.centered_and_justified(|ui| ui.weak(hint));
        return;
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.columns(2, |columns| {
            card(&mut columns[0], "Loudness (EBU R128)", |ui| {
                loudness(ui, &analysis, commands);
            });
            card(&mut columns[1], "Stereo", |ui| stereo(ui, &analysis));
        });
        card(ui, "Spectrum, twelfth octaves (dBFS)", |ui| {
            spectrum(ui, &view.audio);
        });
        card(ui, "Spectrogram, last 30 s", |ui| {
            spectrogram(ui, &mut view.audio, analysis.sample_rate);
        });
    });
}

fn loudness(ui: &mut Ui, analysis: &Analysis, commands: &mut Vec<Command>) {
    let values = &analysis.loudness;
    let error = ui.visuals().error_fg_color;
    let text = |value: Option<f32>| value.map_or("–".to_owned(), |v| format!("{v:.1}"));
    egui::Grid::new("loudness")
        .num_columns(3)
        .min_col_width(60.0)
        .show(ui, |ui| {
            let rows = [
                ("Momentary", values.momentary, "LUFS", false),
                ("Short-term", values.short_term, "LUFS", false),
                ("Integrated", values.integrated, "LUFS", false),
                ("Range", values.range, "LU", false),
                (
                    "True peak",
                    values.true_peak,
                    "dBTP",
                    values.true_peak.is_some_and(|p| p > MAX_TRUE_PEAK),
                ),
            ];
            for (name, value, unit, alert) in rows {
                ui.weak(name);
                let mut value = RichText::new(text(value)).size(17.0).monospace();
                if alert {
                    value = value.color(error);
                }
                ui.label(value);
                ui.weak(unit);
                ui.end_row();
            }
        });
    ui.horizontal(|ui| {
        if let Some(integrated) = values.integrated {
            ui.weak(format!(
                "{:+.1} LU from {TARGET_LUFS:.0} LUFS",
                integrated - TARGET_LUFS
            ));
        }
        let reset = ui.button("Reset");
        if reset
            .on_hover_text("Measure integrated loudness, range and true peak from now on")
            .clicked()
        {
            commands.push(Command::ResetLoudness);
        }
    });
}

fn stereo(ui: &mut Ui, analysis: &Analysis) {
    const SIZE: f32 = 132.0;
    let (track, weak, text) = (
        ui.visuals().extreme_bg_color,
        ui.visuals().weak_text_color(),
        ui.visuals().text_color(),
    );
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(SIZE, SIZE), Sense::hover());
        response.on_hover_text("Vertical: the same on both sides. Horizontal: opposite phase.");
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, track);
        let font = FontId::proportional(10.0);
        let corner = rect.shrink(4.0);
        painter.text(corner.left_top(), Align2::LEFT_TOP, "L", font.clone(), weak);
        painter.text(corner.right_top(), Align2::RIGHT_TOP, "R", font, weak);
        let mut mesh = Mesh::default();
        for [left, right] in &analysis.scope {
            // rotated: the middle is at the top
            let (side, middle) = ((right - left) / 2.0, (left + right) / 2.0);
            let offset = vec2(side, -middle) * SIZE / 2.0;
            let point = Rect::from_center_size(rect.center() + offset, vec2(2.0, 2.0));
            mesh.add_colored_rect(point, text);
        }
        painter.add(Shape::mesh(mesh));

        ui.vertical(|ui| {
            ui.weak("Correlation");
            let value = analysis.correlation;
            let value = value.map_or("–".to_owned(), |c| format!("{c:+.2}"));
            ui.label(RichText::new(value).size(17.0).monospace());
            let width = ui.available_width().min(240.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, track);
            let x = |c: f32| egui::remap_clamp(c, -1.0..=1.0, rect.x_range());
            painter.vline(x(0.0), rect.y_range(), (1.0, weak));
            if let Some(correlation) = analysis.correlation {
                let color = if correlation < 0.0 {
                    ui.visuals().error_fg_color
                } else {
                    text
                };
                let mark = pos2(x(correlation), rect.center().y);
                let mark = Rect::from_center_size(mark, vec2(4.0, 10.0));
                ui.painter().rect_filled(mark, 1.0, color);
            }
            let hint = match analysis.correlation {
                Some(c) if c > 0.999 => "mono",
                Some(c) if c < -0.3 => "opposite phase: cancels out in mono",
                _ => "",
            };
            ui.weak(hint);
        });
    });
}

fn scale(painter: &Painter, rect: Rect, color: Color32, marks: &[(f32, String)]) {
    for (y, text) in marks {
        let font = FontId::proportional(9.0);
        let position = pos2(rect.left(), *y);
        painter.text(position, Align2::LEFT_CENTER, text, font, color);
    }
}

fn spectrum(ui: &mut Ui, audio: &AudioView) {
    let size = vec2(ui.available_width(), 150.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let (track, weak) = (
        ui.visuals().extreme_bg_color,
        ui.visuals().weak_text_color(),
    );
    let signal = ui.visuals().text_color();
    let plot = Rect::from_min_max(
        rect.min + vec2(24.0, 4.0),
        pos2(rect.right(), rect.bottom() - 14.0),
    );
    painter.rect_filled(plot, 0.0, track);
    let y = |db: f32| egui::remap_clamp(db, MIN_DB..=0.0, plot.bottom()..=plot.top());
    let marks: Vec<_> = [0, -20, -40, -60, -80]
        .into_iter()
        .map(|db| (y(db as f32), db.to_string()))
        .collect();
    for (y, _) in &marks {
        painter.hline(plot.x_range(), *y, (1.0, weak.gamma_multiply(0.2)));
    }
    scale(&painter, rect, weak, &marks);

    let width = plot.width() / BANDS as f32;
    for (n, (level, hold)) in audio.bands.iter().zip(audio.hold).enumerate() {
        let left = plot.left() + n as f32 * width;
        let x = egui::Rangef::new(left + 0.5, left + width - 0.5);
        let bar = Rect::from_x_y_ranges(x, y(*level)..=plot.bottom());
        painter.rect_filled(bar, 0.0, signal);
        if hold > MIN_DB {
            let top = y(hold);
            let line = Rect::from_x_y_ranges(x, top..=top + 1.5);
            painter.rect_filled(line, 0.0, weak);
        }
    }
    for (n, name) in OCTAVES.into_iter().enumerate() {
        let (first, distance) = OCTAVE_BANDS;
        let x = plot.left() + (first + n as f32 * distance) * width;
        let font = FontId::proportional(9.0);
        painter.text(
            pos2(x, rect.bottom()),
            Align2::CENTER_BOTTOM,
            name,
            font,
            weak,
        );
    }
    if let Some(pointer) = response.hover_pos().filter(|p| plot.contains(*p)) {
        let band = (((pointer.x - plot.left()) / width) as usize).min(BANDS - 1);
        let frequency = match band_frequency(band) {
            f if f >= 1000.0 => format!("{:.2} kHz", f / 1000.0),
            f => format!("{f:.0} Hz"),
        };
        let level = audio.bands[band];
        response.on_hover_text_at_pointer(format!("{frequency}: {level:.1} dBFS"));
    }
}

fn spectrogram(ui: &mut Ui, audio: &mut AudioView, sample_rate: usize) {
    let size = vec2(ui.available_width(), 200.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let weak = ui.visuals().weak_text_color();
    let plot = rect.with_min_x(rect.left() + 24.0);
    let texture = audio.texture(ui.ctx()).id();
    let painter = ui.painter_at(rect);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture, plot, uv, Color32::WHITE);

    let top = sample_rate as f32 / 2000.0;
    let y = |khz: f32| egui::remap(khz, 0.0..=top, plot.bottom()..=plot.top());
    let marks: Vec<_> = (1..)
        .map(|n| n as f32 * 5.0)
        .take_while(|khz| *khz < top - 1.0)
        .map(|khz| (y(khz), format!("{khz:.0}k")))
        .collect();
    scale(&painter, rect, weak, &marks);
    if let Some(pointer) = response.hover_pos().filter(|p| plot.contains(*p)) {
        let khz = egui::remap(pointer.y, plot.bottom()..=plot.top(), 0.0..=top);
        painter.hline(plot.x_range(), pointer.y, (1.0, Color32::WHITE));
        response.on_hover_text_at_pointer(format!("{khz:.1} kHz"));
    }
}
