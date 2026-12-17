//! The playing service, level meter and volume. Independent of the selected service.

use egui::{
    Align, Label, Layout, Response, RichText, Role, Sense, Slider, Ui, UiBuilder, WidgetInfo, vec2,
};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::format::time_of_day;
use edinburgh_app_core::model::{Replay, State};
use edinburgh_app_core::recorder::Recording;

use super::icons::Icon;
use super::widgets::{primary_icon_button, strong};
use super::{Page, Tab, View, logo};

const HEIGHT: f32 = 40.0;
const BUTTON: egui::Vec2 = vec2(HEIGHT, HEIGHT);

pub fn show(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    ui.add_space(8.0);
    let row = vec2(ui.available_width(), HEIGHT);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        volume(ui, view, commands);
        ui.add_space(8.0);
        let width = (ui.available_width() * 0.4).clamp(300.0, 520.0);
        super::meter::show(ui, &mut view.meter, width);
        ui.add_space(8.0);
        // what is left
        let rest = ui.available_size();
        ui.allocate_ui_with_layout(
            rest,
            Layout::left_to_right(Align::Center),
            |ui| match &state.replay {
                Some(replay) => recorded(ui, state, recording, replay, view, commands),
                None => service(ui, state, view, commands),
            },
        );
    });
    ui.add_space(8.0);
}

fn volume(ui: &mut Ui, view: &mut View, commands: &mut Vec<Command>) {
    let slider = Slider::new(&mut view.volume, 0.0..=1.0).show_value(false);
    let slider = ui.add(slider);
    let label = ui.weak("Volume").id;
    if slider.labelled_by(label).changed() {
        commands.push(Command::Volume(view.volume));
    }
}

fn service(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    if let Some(playing) = state.playing.and_then(|id| state.component(id)) {
        if primary_icon_button(ui, Icon::Stop, "Stop", BUTTON, true).clicked() {
            commands.push(Command::Stop);
        }
        logo(ui, state, &mut view.textures, &playing, HEIGHT);
        let dl = state
            .pad
            .get(&playing.id.scid)
            .and_then(|p| p.dl.as_ref())
            .map(|dl| dl.decode_label())
            .unwrap_or_default();
        if title(ui, playing.label, &dl)
            .on_hover_text("Show this service")
            .clicked()
        {
            view.selected = Some(playing.id);
            view.open(Tab::Service);
        }
        return;
    }

    let selected = view.selected.and_then(|id| state.component(id));
    let selected = selected.filter(|c| c.is_audio());
    let play = primary_icon_button(ui, Icon::Play, "Play", BUTTON, selected.is_some());
    if let Some(selected) = selected {
        if play.clicked() {
            commands.push(Command::Play(selected.id));
        }
        ui.add(Label::new(RichText::new(selected.label).weak()).truncate());
    }
}

/// Playback of the recording.
fn recorded(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    replay: &Replay,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    const STEP_MS: i64 = 10_000;
    let Replay { id, label, .. } = replay;
    let position = replay.position();
    let track = recording.track(*id);
    if primary_icon_button(ui, Icon::Stop, "Stop", BUTTON, true).clicked() {
        commands.push(Command::Stop);
    }
    let (first, last) = track.map_or((position, position), |t| t.range());
    for (text, hint, time) in [
        ("−10 s", "10 seconds back", position - STEP_MS),
        ("+10 s", "10 seconds forward", position + STEP_MS),
    ] {
        if ui.button(text).on_hover_text(hint).clicked() {
            commands.push(Command::Replay(*id, time.min(last - 1000).max(first)));
        }
    }
    let live = state.component(*id).is_some();
    if ui
        .add_enabled(live, egui::Button::new("Live"))
        .on_hover_text("Play what is received now")
        .clicked()
    {
        commands.push(Command::Play(*id));
    }
    let time = time_of_day(recording.origin + position);
    let dl = track
        .and_then(|t| t.label_at(position))
        .map_or("", |l| l.text.as_str());
    if title(ui, label, &format!("{time}  {dl}"))
        .on_hover_text("Show the recording")
        .clicked()
    {
        view.page = Page::Recorder;
    }
}

fn title(ui: &mut Ui, name: &str, dl: &str) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let builder = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::top_down(Align::Min));
    let mut ui = ui.new_child(builder);
    ui.spacing_mut().item_spacing.y = 2.0;
    let hovered = response.hovered() || response.has_focus();
    let mut name = strong(name);
    if hovered {
        name = name.underline();
    }
    ui.add(Label::new(name).selectable(false).truncate());
    let dl = RichText::new(dl.replace(['\n', '\r'], " ")).small().weak();
    ui.add(Label::new(dl).selectable(false).truncate());
    response
}
