//! Multitrack view of the recording: one lane per service, all with the same time axis.

use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, ComboBox, FontId, Mesh, Painter, Rect, RichText, ScrollArea, Sense, Ui, pos2,
    vec2,
};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::format::{duration, size, time_of_day};
use edinburgh_app_core::history::{History, Slide, Text};
use edinburgh_app_core::model::{ComponentId, State};
use edinburgh_app_core::pad::{DL_RGB, MOT_RGB};
use edinburgh_app_core::recorder::{BUCKET_MS, Recording, Settings, Track};

use super::{Textures, View, history, properties, theme, widgets};

const NAME_WIDTH: f32 = 170.0;
const AXIS_HEIGHT: f32 = 20.0;
const LABEL_HEIGHT: f32 = 15.0;
const WAVE_HEIGHT: f32 = 40.0;
const LANE_HEIGHT: f32 = LABEL_HEIGHT + WAVE_HEIGHT;
/// Of the squares for labels and slides.
const MARKER: f32 = 7.0;
const MARKER_DISTANCE: f32 = MARKER + 2.0;
/// Range of the waveform in dB.
const RANGE_DB: f32 = 60.0;
const MIN_SPAN_MS: f64 = 2000.0;
const SILENCES_INTERVAL: Duration = Duration::from_secs(1);
/// Playback of a silence starts before it.
const LEAD_MS: i64 = 3000;
const MAX_SILENCES: usize = 200;

struct Silence {
    id: ComponentId,
    label: String,
    start: i64,
    end: i64,
}

pub struct RecorderView {
    pub settings: Settings,
    /// Visible duration in ms.
    span: f64,
    /// Time at the right edge. None: the latest.
    end: Option<f64>,
    decibel: bool,
    silence_db: f32,
    silence_s: f32,
    silences: Vec<Silence>,
    updated: Option<Instant>,
    /// Playback was visible, so the view follows it.
    followed: bool,
}

impl Default for RecorderView {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            span: 60_000.0,
            end: None,
            decibel: false,
            silence_db: -60.0,
            silence_s: 2.5,
            silences: Vec::new(),
            updated: None,
            followed: false,
        }
    }
}

impl RecorderView {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            ..Default::default()
        }
    }

    fn update_silences(&mut self, recording: &Recording) {
        if self
            .updated
            .is_some_and(|u| u.elapsed() < SILENCES_INTERVAL)
        {
            return;
        }
        self.updated = Some(Instant::now());
        self.silences.clear();
        for track in &recording.tracks {
            let min_ms = (self.silence_s * 1000.0) as i64;
            let silences = track.silences(self.silence_db, min_ms);
            self.silences
                .extend(silences.into_iter().map(|(start, end)| Silence {
                    id: track.id,
                    label: track.label.clone(),
                    start,
                    end,
                }));
        }
        self.silences.sort_by_key(|s| std::cmp::Reverse(s.start));
    }

    /// Keep the view within the recording. At the right edge it follows the latest audio.
    fn limit(&mut self, first: f64, last: f64) {
        self.span = self.span.clamp(MIN_SPAN_MS, (last - first).max(60_000.0));
        self.end = self
            .end
            .map(|end| end.max(first + self.span))
            .filter(|end| *end < last);
    }
}

/// The visible part of the time axis.
#[derive(Clone, Copy)]
struct Axis {
    x: egui::Rangef,
    from: f64,
    ms_per_point: f64,
}

impl Axis {
    fn x(&self, time: i64) -> f32 {
        self.x.min + ((time as f64 - self.from) / self.ms_per_point) as f32
    }

    fn time(&self, x: f32) -> i64 {
        (self.from + f64::from(x - self.x.min) * self.ms_per_point) as i64
    }
}

struct Lane<'a> {
    id: ComponentId,
    label: &'a str,
    track: Option<&'a Track>,
}

/// Services of the ensemble, and what was recorded of others.
fn lanes<'a>(state: &'a State, recording: &'a Recording) -> Vec<Lane<'a>> {
    let mut lanes: Vec<_> = state
        .components()
        .iter()
        .filter(|c| c.is_audio())
        .map(|c| Lane {
            id: c.id,
            label: c.label,
            track: recording.track(c.id),
        })
        .collect();
    for track in &recording.tracks {
        if !lanes.iter().any(|l| l.id == track.id) {
            lanes.push(Lane {
                id: track.id,
                label: &track.label,
                track: Some(track),
            });
        }
    }
    lanes
}

pub fn show(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    let before = view.recorder.settings.clone();
    let ranges = recording.tracks.iter().map(Track::range);
    let last = recording.clock as f64;
    let first = ranges.map(|r| r.0 as f64).fold(last, f64::min);

    toolbar(ui, recording, &mut view.recorder, last - first, commands);
    if let Some(error) = &recording.error {
        widgets::error(ui, error);
    }
    view.recorder.update_silences(recording);
    let lanes = lanes(state, recording);
    if lanes.is_empty() {
        ui.centered_and_justified(|ui| ui.weak("Connect to an ensemble to record its services."));
    } else {
        silences(ui, recording, &mut view.recorder, commands);
        timeline(ui, state, recording, view, &lanes, (first, last), commands);
    }

    history::enlarged(ui, &state.history, view);

    if view.recorder.settings != before {
        commands.push(Command::Record(view.recorder.settings.clone()));
    }
}

fn toolbar(
    ui: &mut Ui,
    recording: &Recording,
    view: &mut RecorderView,
    recorded: f64,
    commands: &mut Vec<Command>,
) {
    ui.horizontal_wrapped(|ui| {
        let text = if view.settings.enabled {
            "Stop recording"
        } else {
            "Record"
        };
        if widgets::primary_button(ui, text, true).clicked() {
            view.settings.enabled = !view.settings.enabled;
        }
        let name = |minutes: u32| match minutes {
            m if m < 60 => format!("{m} min"),
            m => format!("{} h", m / 60),
        };
        let label = ui.weak("Keep").id;
        ComboBox::from_id_salt("duration")
            .width(70.0)
            .selected_text(name(view.settings.minutes))
            .show_ui(ui, |ui| {
                for minutes in [10, 30, 60, 120, 240, 720, 1440] {
                    ui.selectable_value(&mut view.settings.minutes, minutes, name(minutes));
                }
            })
            .response
            .labelled_by(label);
        if recording.tracks.is_empty() {
            return;
        }
        ui.weak(format!(
            "{} recorded, {}",
            duration(recorded as i64 / 1000),
            size(recording.bytes())
        ));
        if ui
            .button("Delete")
            .on_hover_text("Delete everything recorded")
            .clicked()
        {
            commands.push(Command::ClearRecording);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.weak("Zoom");
        for (text, minutes) in [("10 s", 1.0 / 6.0), ("1 min", 1.0), ("10 min", 10.0)] {
            if ui.button(text).clicked() {
                zoom(view, minutes * 60_000.0 / view.span, recorded, 1.0);
            }
        }
        if ui.button("All").clicked() {
            view.span = recorded;
            view.end = None;
        }
        let live = view.end.is_none();
        if ui
            .selectable_label(live, "Follow")
            .on_hover_text("Keep the latest audio in view")
            .clicked()
        {
            view.end = None;
        }
        ui.separator();
        ui.weak("Scale");
        let scales = [(false, "Linear"), (true, "dB")];
        widgets::segmented(ui, &mut view.decibel, &scales);
        ui.separator();
        let label = ui.weak("Silence below").id;
        let level = egui::DragValue::new(&mut view.silence_db)
            .range(-100.0..=-20.0)
            .suffix(" dBFS");
        let level = ui.add(level).labelled_by(label);
        let label = ui.weak("for").id;
        let time = egui::DragValue::new(&mut view.silence_s)
            .range(0.2..=60.0)
            .speed(0.1)
            .suffix(" s");
        if level.union(ui.add(time).labelled_by(label)).changed() {
            view.updated = None;
        }
    });
}

/// `anchor`: the part of the view that stays where it is, 1.0 for the right edge.
fn zoom(view: &mut RecorderView, factor: f64, recorded: f64, anchor: f64) {
    let span = (view.span * factor).clamp(MIN_SPAN_MS, recorded.max(60_000.0));
    view.end = view
        .end
        .map(|end| end + (span - view.span) * (1.0 - anchor));
    view.span = span;
}

fn silences(
    ui: &mut Ui,
    recording: &Recording,
    view: &mut RecorderView,
    commands: &mut Vec<Command>,
) {
    let title = format!("Silences ({})", view.silences.len());
    egui::CollapsingHeader::new(title)
        .id_salt("silences")
        .show(ui, |ui| {
            if view.silences.is_empty() {
                ui.weak("none");
            }
            ScrollArea::vertical()
                .id_salt("silences")
                .max_height(140.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for silence in view.silences.iter().take(MAX_SILENCES) {
                        let text = format!(
                            "{}   {:>5.1} s   {}",
                            time_of_day(recording.origin + silence.start),
                            (silence.end - silence.start) as f32 / 1000.0,
                            silence.label
                        );
                        let text = RichText::new(text).monospace();
                        if ui
                            .selectable_label(false, text)
                            .on_hover_text("Play from 3 seconds before")
                            .clicked()
                        {
                            let start = silence.start - LEAD_MS;
                            commands.push(Command::Replay(silence.id, start));
                            view.end = Some(silence.start as f64 + view.span / 2.0);
                        }
                    }
                });
        });
}

fn timeline(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    lanes: &[Lane],
    (first, last): (f64, f64),
    commands: &mut Vec<Command>,
) {
    let recorder = &mut view.recorder;
    let size = vec2(ui.available_width(), AXIS_HEIGHT);
    let (header, _) = ui.allocate_exact_size(size, Sense::hover());
    let x = egui::Rangef::new(header.left() + NAME_WIDTH, header.right());
    if x.span() < 50.0 {
        return;
    }
    let area = Rect::from_x_y_ranges(x, header.top()..=ui.max_rect().bottom());

    // pinch or ctrl + wheel zooms, scrolling sideways moves
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|p| area.contains(*p) && ui.rect_contains_pointer(area));
    if let Some(pointer) = pointer {
        let (factor, scrolled) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta().x));
        if factor != 1.0 {
            let anchor = f64::from((pointer.x - x.min) / x.span());
            // what is at the pointer stays there
            recorder.end.get_or_insert(last);
            zoom(recorder, 1.0 / f64::from(factor), last - first, anchor);
        }
        if scrolled != 0.0 {
            pan(recorder, scrolled, x.span(), last);
        }
    }
    let position = state.replay.as_ref().map(|r| r.position());
    recorder.limit(first, last);
    follow(recorder, position, last);
    recorder.limit(first, last);

    let end = recorder.end.unwrap_or(last);
    let axis = Axis {
        x,
        from: end - recorder.span,
        ms_per_point: recorder.span / f64::from(x.span()),
    };
    ticks(ui, header, area, &axis, recording.origin);

    let mut dragged = 0.0;
    let output = ScrollArea::vertical()
        .id_salt("lanes")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for lane in lanes {
                ui.push_id(lane.id, |ui| {
                    dragged += show_lane(ui, state, recording, view, lane, &axis, commands);
                });
            }
        });
    let recorder = &mut view.recorder;
    if dragged != 0.0 {
        pan(recorder, dragged, x.span(), last);
        recorder.limit(first, last);
    }

    let bottom = output.inner_rect.bottom();
    let area = Rect::from_x_y_ranges(x, header.top()..=bottom);
    let painter = ui.painter_at(area);
    if let Some(position) = position {
        let color = ui.visuals().hyperlink_color;
        painter.vline(axis.x(position), area.y_range(), (2.0, color));
    }
    if let Some(pointer) = pointer.filter(|p| p.y < bottom) {
        let color = ui.visuals().text_color();
        painter.vline(pointer.x, area.y_range(), (1.0, color.gamma_multiply(0.5)));
    }
}

fn pan(view: &mut RecorderView, points: f32, width: f32, last: f64) {
    let moved = f64::from(points) / f64::from(width) * view.span;
    view.end = Some(view.end.unwrap_or(last) - moved);
}

/// Turn the page when playback leaves the view at the right.
fn follow(view: &mut RecorderView, position: Option<i64>, last: f64) {
    let Some(position) = position.map(|p| p as f64) else {
        view.followed = false;
        return;
    };
    let end = view.end.unwrap_or(last);
    let visible = (end - view.span..=end).contains(&position);
    if !visible && view.followed && view.end.is_some() && position > end {
        view.end = Some(position + 0.9 * view.span);
    }
    view.followed = visible || (view.followed && position > end);
}

fn ticks(ui: &Ui, header: Rect, area: Rect, axis: &Axis, origin: i64) {
    const STEPS: [i64; 14] = [
        1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200,
    ];
    let weak = ui.visuals().weak_text_color();
    let painter = ui.painter_at(area);
    let step = STEPS
        .into_iter()
        .map(|s| s * 1000)
        .find(|s| *s as f64 / axis.ms_per_point >= 80.0)
        .unwrap_or(14_400_000);
    let mut time = (axis.from as i64 + origin).div_euclid(step) * step;
    loop {
        let x = axis.x(time - origin);
        if x > axis.x.max {
            break;
        }
        painter.vline(x, area.y_range(), (1.0, weak.gamma_multiply(0.2)));
        painter.text(
            pos2(x + 3.0, header.center().y),
            Align2::LEFT_CENTER,
            time_of_day(time),
            FontId::proportional(10.0),
            weak,
        );
        time += step;
    }
}

/// Returns how far it was dragged.
fn show_lane(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    lane: &Lane,
    axis: &Axis,
    commands: &mut Vec<Command>,
) -> f32 {
    let size = vec2(ui.available_width(), LANE_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return 0.0;
    }
    let names = rect.with_max_x(axis.x.min - 8.0);
    let builder = egui::UiBuilder::new().max_rect(names);
    ui.scope_builder(builder, |ui| {
        name(ui, state, &mut view.recorder, lane, commands)
    });

    let plot = Rect::from_x_y_ranges(axis.x, rect.y_range());
    let response = ui.interact(plot, ui.scope_id().with("plot"), Sense::click_and_drag());
    let painter = ui.painter_at(plot);
    let heard = state.heard() == Some(lane.id);
    let wave = plot.with_min_y(plot.top() + LABEL_HEIGHT);
    let fill = if heard {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().window_fill
    };
    painter.rect_filled(wave, theme::RADIUS, fill);
    let Some(track) = lane.track else {
        return response.drag_delta().x;
    };

    let row = plot.with_max_y(wave.top() - 2.0);
    let markers = markers(track, axis);
    labels(&painter, row, track, axis, &markers, ui.visuals());
    let warning = ui.visuals().warn_fg_color;
    for silence in view.recorder.silences.iter().filter(|s| s.id == lane.id) {
        let x = axis.x(silence.start)..=axis.x(silence.end).max(axis.x(silence.start) + 1.0);
        let mark = Rect::from_x_y_ranges(x, wave.y_range());
        painter.rect_filled(mark, 0.0, warning.gamma_multiply(0.35));
    }
    let color = ui.visuals().text_color();
    waveform(&painter, wave, track, axis, view.recorder.decibel, color);

    let pointer = response.hover_pos().filter(|_| !response.dragged());
    let clicked = response.clicked();
    let delta = response.drag_delta().x;
    let marker = pointer.filter(|p| p.y < wave.top()).and_then(|p| {
        let distance = |m: &&Marker| (m.x - p.x).abs();
        let near = markers.iter().filter(|m| distance(m) <= MARKER);
        near.min_by(|a, b| distance(a).total_cmp(&distance(b)))
    });
    if let Some(marker) = marker {
        let mut response = response;
        if let Content::Slide { slide, .. } = marker.content {
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if clicked {
                view.slide = Some(slide.clone());
            }
        } else if clicked {
            commands.push(Command::Replay(lane.id, marker.time));
        }
        let title = time_of_day(recording.origin + marker.time);
        let title = format!("{title}  {}", lane.label);
        response.on_hover_ui_at_pointer(|ui| {
            ui.label(widgets::strong(title));
            details(ui, &state.history, &mut view.textures, &marker.content);
        });
    } else if let Some(time) = pointer.map(|p| axis.time(p.x)) {
        if clicked {
            commands.push(Command::Replay(lane.id, time));
        }
        let levels = track.level(time, time + (axis.ms_per_point as i64).max(BUCKET_MS));
        response.on_hover_ui_at_pointer(|ui| {
            let title = format!("{}  {}", time_of_day(recording.origin + time), lane.label);
            ui.label(widgets::strong(title));
            match levels {
                Some([peak, rms]) => {
                    ui.label(format!("Peak {peak:.1} dBFS, RMS {rms:.1} dBFS"));
                }
                None => {
                    ui.weak("not recorded");
                }
            }
            if let Some(dl) = track.label_at(time) {
                ui.weak(&dl.text);
            }
        });
    }
    delta
}

fn name(
    ui: &mut Ui,
    state: &State,
    view: &mut RecorderView,
    lane: &Lane,
    commands: &mut Vec<Command>,
) {
    let sid = lane.id.sid;
    ui.horizontal_centered(|ui| {
        let mut included = !view.settings.excluded.contains(&sid);
        let hint = "Record this service";
        if ui.checkbox(&mut included, "").on_hover_text(hint).changed() {
            if included {
                view.settings.excluded.remove(&sid);
            } else {
                view.settings.excluded.insert(sid);
            }
        }
        let mut text = RichText::new(lane.label);
        if state.heard() == Some(lane.id) {
            text = text.color(theme::live(ui.visuals()));
        } else if !included {
            text = text.weak();
        }
        // the same moment of another service
        let replayed = state.replay.as_ref().filter(|_| lane.track.is_some());
        let hint = match replayed {
            Some(_) => "Listen to this service at the same time",
            None => "Play live",
        };
        let label = egui::Button::new(text)
            .frame_when_inactive(false)
            .truncate();
        if ui.add(label).on_hover_text(hint).clicked() {
            commands.push(match replayed {
                Some(replay) => Command::Replay(lane.id, replay.position()),
                None => Command::Play(lane.id),
            });
        }
    });
}

enum Content<'a> {
    Label(&'a Text),
    Slide {
        slide: &'a Slide,
        /// The same as before.
        repeated: bool,
    },
}

/// Something received in the PAD.
struct Marker<'a> {
    /// Center
    x: f32,
    time: i64,
    content: Content<'a>,
}

/// What was received in the visible time, as far as there is room. Labels first, then slides.
fn markers<'a>(track: &'a Track, axis: &Axis) -> Vec<Marker<'a>> {
    /// A slide can be repeated every few seconds.
    const REPEATED_DISTANCE: f32 = 40.0;
    // one for each slot. The slots are at fixed times: otherwise the choice changes while it moves
    let slot = |time: i64, distance: f32| {
        (time as f64 / (f64::from(distance) * axis.ms_per_point)).floor() as i64
    };
    let x = |time: i64| axis.x(time) + MARKER / 2.0;
    let to = axis.time(axis.x.max);
    let from = slot(axis.time(axis.x.min), REPEATED_DISTANCE) as f64;
    let from = (from * f64::from(REPEATED_DISTANCE) * axis.ms_per_point) as i64;

    let mut markers = Vec::new();
    let mut last = None;
    let first = track.labels.partition_point(|(time, _)| *time < from);
    for (time, text) in track.labels.range(first..).take_while(|l| l.0 < to) {
        if last.replace(slot(*time, MARKER_DISTANCE)) != Some(slot(*time, MARKER_DISTANCE)) {
            markers.push(Marker {
                x: x(*time),
                time: *time,
                content: Content::Label(text),
            });
        }
    }

    let labels: Vec<_> = markers.iter().map(|m| m.x).collect();
    let mut last = None;
    let first = track.slides.partition_point(|(time, _)| *time < from);
    let mut previous = first.checked_sub(1).map(|n| &track.slides[n].1.md5);
    for (time, slide) in track.slides.range(first..).take_while(|s| s.0 < to) {
        let repeated = previous.replace(&slide.md5) == Some(&slide.md5);
        let distance = if repeated {
            REPEATED_DISTANCE
        } else {
            MARKER_DISTANCE
        };
        if last.is_some_and(|last| slot(last, distance) == slot(*time, distance)) {
            continue;
        }
        last = Some(*time);
        markers.push(Marker {
            x: beside(x(*time), labels.iter().copied()),
            time: *time,
            content: Content::Slide { slide, repeated },
        });
    }
    markers
}

/// The first place from `x` on that is not covered by a marker. `markers` are ordered.
fn beside(x: f32, markers: impl Iterator<Item = f32>) -> f32 {
    markers.fold(x, |x, marker| {
        if (marker - x).abs() < MARKER_DISTANCE {
            marker + MARKER_DISTANCE
        } else {
            x
        }
    })
}

/// The dynamic labels, each from the time at which it was received, and the markers.
fn labels(
    painter: &Painter,
    row: Rect,
    track: &Track,
    axis: &Axis,
    markers: &[Marker],
    visuals: &egui::Visuals,
) {
    const MIN_WIDTH: f32 = 30.0;
    let color = visuals.weak_text_color();
    let (from, to) = (axis.time(axis.x.min), axis.time(axis.x.max));
    let first = track.labels.partition_point(|(start, _)| *start <= from);
    let first = first.saturating_sub(1);
    let labels = track.labels.range(first..);
    let end = row.right().min(axis.x(track.range().1));
    let mut ordered: Vec<_> = markers.iter().map(|m| m.x).collect();
    ordered.sort_by(f32::total_cmp);
    for (n, (start, text)) in labels.enumerate().take_while(|(_, l)| l.0 < to) {
        let next = track.labels.get(first + n + 1);
        let mut left = axis.x(*start).max(row.left());
        let right = next.map_or(end, |(next, _)| axis.x(*next).min(end));
        if right - left < MIN_WIDTH {
            continue;
        }
        // behind the markers at its start
        left = beside(left, ordered.iter().copied());
        let clip = Rect::from_x_y_ranges(left..=(right - 4.0).max(left), row.y_range());
        painter
            .with_clip_rect(clip.intersect(painter.clip_rect()))
            .text(
                pos2(left, clip.center().y),
                Align2::LEFT_CENTER,
                text.text.replace(['\n', '\r'], " "),
                FontId::proportional(10.0),
                color,
            );
    }
    for marker in markers {
        let square = Rect::from_center_size(pos2(marker.x, row.center().y), vec2(MARKER, MARKER));
        // a text can be below
        let cleared = square.expand2(vec2(2.0, 2.0));
        painter.rect_filled(cleared, 0.0, visuals.panel_fill);
        let ([r, g, b], strength) = match marker.content {
            Content::Label(_) => (DL_RGB, 1.0),
            Content::Slide { repeated, .. } => (MOT_RGB, if repeated { 0.4 } else { 1.0 }),
        };
        let color = Color32::from_rgb(r, g, b).gamma_multiply(strength);
        painter.rect_filled(square, 1.0, color);
    }
}

fn details(ui: &mut Ui, history: &History, textures: &mut Textures, content: &Content) {
    match content {
        Content::Label(text) => {
            ui.weak(if text.tags.is_empty() {
                "Dynamic label"
            } else {
                "Dynamic label with DL+"
            });
            ui.label(&text.text);
            if !text.tags.is_empty() {
                let tags = text.tags.iter().map(|(kind, value)| (kind.as_str(), value));
                properties(ui, "tags", tags);
            }
        }
        Content::Slide { slide, repeated } => {
            let decode = || history.pixels(slide);
            match textures.get_or_decode(ui.ctx(), &slide.md5, decode) {
                Some(texture) => {
                    ui.add(egui::Image::new(texture).max_size(vec2(320.0, 240.0)));
                }
                None => {
                    ui.weak("The image cannot be shown");
                }
            }
            let mut facts = vec![slide.mimetype.clone()];
            facts.extend(slide.dimensions.clone());
            facts.push(size(slide.len as u64));
            if *repeated {
                facts.push("received again".into());
            }
            ui.weak(facts.join(" • "));
            for link in &slide.links {
                ui.weak(link);
            }
        }
    }
}

/// Peaks, and the RMS in front.
fn waveform(
    painter: &Painter,
    rect: Rect,
    track: &Track,
    axis: &Axis,
    decibel: bool,
    color: Color32,
) {
    let amplitude = |db: f32| {
        let part = if decibel {
            1.0 + db / RANGE_DB
        } else {
            10f32.powf(db / 20.0)
        };
        // silence remains visible as a line
        (part.clamp(0.0, 1.0) * (rect.height() / 2.0 - 1.0)).max(0.5)
    };
    // steps at fixed times: otherwise the shape changes while it moves
    let step = axis.ms_per_point.max(BUCKET_MS as f64);
    let (first, last) = track.range();
    let from = (axis.from.max(first as f64) / step).floor() as i64;
    let to = f64::from(axis.x.span()) * axis.ms_per_point + axis.from;
    let to = (to.min(last as f64) / step).ceil() as i64;
    let y = rect.center().y;
    let mut mesh = Mesh::default();
    for n in from..to {
        let (start, end) = ((n as f64 * step) as i64, ((n + 1) as f64 * step) as i64);
        let Some(levels) = track.level(start, end) else {
            continue;
        };
        let x = axis.x(start)..=axis.x(end);
        for (db, color) in levels.into_iter().zip([color.gamma_multiply(0.45), color]) {
            let height = amplitude(db);
            let bar = Rect::from_x_y_ranges(x.clone(), y - height..=y + height);
            mesh.add_colored_rect(bar, color);
        }
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_latest_audio_until_moved() {
        let mut view = RecorderView::default();
        view.limit(0.0, 600_000.0);
        assert_eq!((view.end, view.span), (None, 60_000.0));

        // half a view back
        pan(&mut view, 50.0, 100.0, 600_000.0);
        view.limit(0.0, 600_000.0);
        assert_eq!(view.end, Some(570_000.0));
        // the middle stays where it is
        zoom(&mut view, 0.5, 600_000.0, 0.5);
        assert_eq!((view.end, view.span), (Some(555_000.0), 30_000.0));

        pan(&mut view, -1000.0, 100.0, 600_000.0);
        view.limit(0.0, 600_000.0);
        assert_eq!(view.end, None);
        pan(&mut view, 1e6, 100.0, 600_000.0);
        view.limit(0.0, 600_000.0);
        assert_eq!(view.end, Some(30_000.0));
    }

    #[test]
    fn turns_the_page_with_the_playback() {
        let mut view = RecorderView {
            end: Some(100_000.0),
            ..Default::default()
        };
        follow(&mut view, Some(99_000), 600_000.0);
        follow(&mut view, Some(100_100), 600_000.0);
        assert_eq!(view.end, Some(154_100.0));
        // moved away by the user: stays there
        view.end = Some(400_000.0);
        follow(&mut view, Some(101_000), 600_000.0);
        follow(&mut view, Some(102_000), 600_000.0);
        assert_eq!(view.end, Some(400_000.0));
    }

    #[test]
    fn marks_labels_and_slides_at_the_same_places_while_moving() {
        use edinburgh_app_core::history::Seen;
        let mut track = Track::new(ComponentId { sid: 1, scid: 1 });
        let text = |text: &str| Text {
            seen: Seen::once(0),
            text: text.into(),
            tags: Vec::new(),
        };
        let slide = |md5: &str| Slide {
            seen: Seen::once(0),
            md5: md5.into(),
            mimetype: "image/png".into(),
            len: 1,
            dimensions: None,
            links: Vec::new(),
            data: None,
        };
        track.labels.push_back((10_000, text("A")));
        // received at the same time as the label, then again every 2 s
        for n in 0..10 {
            track.slides.push_back((10_000 + n * 2000, slide("1")));
        }
        track.slides.push_back((29_000, slide("2")));
        let shown = |from: f64| -> Vec<_> {
            let axis = Axis {
                x: egui::Rangef::new(0.0, 400.0),
                from,
                ms_per_point: 100.0,
            };
            let markers = markers(&track, &axis);
            let visible = markers.iter().filter(|m| m.time >= 15_000);
            visible.map(|m| m.time).collect()
        };
        assert_eq!(shown(0.0), [16_000, 20_000, 24_000, 28_000, 29_000]);
        for from in (0..150).map(|n| f64::from(n) * 100.0) {
            assert_eq!(shown(from), shown(0.0), "{from}");
        }

        let axis = Axis {
            x: egui::Rangef::new(0.0, 400.0),
            from: 0.0,
            ms_per_point: 100.0,
        };
        let all = markers(&track, &axis);
        assert_eq!((all[0].time, all[1].time), (10_000, 10_000));
        assert_eq!(all[1].x - all[0].x, MARKER_DISTANCE);
        let repeated = |m: &Marker| matches!(m.content, Content::Slide { repeated: true, .. });
        assert!(!repeated(&all[1]) && repeated(&all[2]) && !repeated(&all[all.len() - 1]));
    }

    #[test]
    fn shows_details_of_a_label_and_enlarges_a_slide() {
        use edinburgh_app_core::history::Seen;
        let mut track = Track::new(ComponentId { sid: 1, scid: 1 });
        let text = Text {
            seen: Seen::once(0),
            text: "Artist - Title".into(),
            tags: vec![("ITEM.TITLE".into(), "Title".into())],
        };
        let slide = Slide {
            seen: Seen::once(0),
            md5: "1".into(),
            mimetype: "image/png".into(),
            len: 1,
            dimensions: None,
            links: Vec::new(),
            data: None,
        };
        track.labels.push_back((20_000, text));
        track.slides.push_back((40_000, slide));
        let mut recording = Recording::default();
        recording.clock = 60_000;
        recording.tracks.push(track);

        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let mut view = View::default();
        let mut now = 0.0;
        let mut frame = |view: &mut View, events: Vec<egui::Event>| {
            now += 0.2;
            let size = vec2(NAME_WIDTH + 600.0, 400.0);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(now),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                show(ui, &State::default(), &recording, view, &mut Vec::new());
            });
            output.textures_delta.clear();
            format!("{:?}", output.shapes)
        };
        frame(&mut view, Vec::new());

        // 100 ms per point. One of the heights is that of the markers
        let (label, slide) = (NAME_WIDTH + 203.0, NAME_WIDTH + 403.0);
        let mut details = false;
        for y in (0..80).map(|n| n as f32 * 5.0) {
            frame(&mut view, vec![egui::Event::PointerMoved(pos2(label, y))]);
            for _ in 0..5 {
                details |= frame(&mut view, Vec::new()).contains("ITEM.TITLE");
            }
        }
        assert!(details);
        assert_eq!(view.slide, None);
        for y in (0..80).map(|n| n as f32 * 5.0) {
            let pos = pos2(slide, y);
            frame(&mut view, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let event = egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(&mut view, vec![event]);
            }
            if view.slide.is_some() {
                return;
            }
        }
        panic!("no slide was opened");
    }
}
