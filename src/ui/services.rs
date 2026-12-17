//! Service list with filter: click selects, double click or the button plays. Data services are
//! in a group of their own.

use egui::{
    Align, Key, KeyboardShortcut, Label, Layout, Modifiers, Response, RichText, Role, ScrollArea,
    Sense, TextEdit, Ui, UiBuilder, WidgetInfo, vec2,
};

use super::icons::{self, Icon};
use super::widgets::{caption, icon_button, row_background, strong};
use super::{View, logo, theme};
use edinburgh_app_core::backend::Command;
use edinburgh_app_core::model::{Component, ComponentId, State};

pub const LOGO_SIZE: f32 = 32.0;
const BUTTON: egui::Vec2 = vec2(32.0, 32.0);
const FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);

#[derive(Default)]
pub struct ServiceList {
    filter: String,
    data_closed: bool,
    /// The selection was changed with the keyboard: bring it into view.
    scroll: bool,
}

impl ServiceList {
    /// The audio and the data services shown, in this order.
    fn shown<'a>(&self, state: &'a State) -> (Vec<Component<'a>>, Vec<Component<'a>>) {
        let filter = self.filter.trim().to_lowercase();
        let components = state.components().into_iter();
        components
            .filter(|c| matches(c, &filter))
            .partition(Component::is_audio)
    }

    /// Matches are shown in any case.
    fn data_open(&self) -> bool {
        !self.data_closed || !self.filter.trim().is_empty()
    }

    /// The service shown before / after the selected one.
    pub fn select(
        &mut self,
        state: &State,
        selected: Option<ComponentId>,
        before: bool,
    ) -> Option<ComponentId> {
        let (mut shown, data) = self.shown(state);
        if self.data_open() {
            shown.extend(data);
        }
        let next = match shown.iter().position(|c| Some(c.id) == selected) {
            Some(index) if before => index.saturating_sub(1),
            Some(index) => (index + 1).min(shown.len() - 1),
            None => 0,
        };
        self.scroll = true;
        shown.get(next).map_or(selected, |c| Some(c.id))
    }
}

/// `filter` in lower case.
fn matches(component: &Component, filter: &str) -> bool {
    [component.label, component.short_label]
        .iter()
        .any(|text| text.to_lowercase().contains(filter))
        || format!("0x{:04x}", component.id.sid).contains(filter)
}

pub fn show(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    if state.components().is_empty() {
        ui.centered_and_justified(|ui| ui.weak("no services"));
        return;
    }
    ui.add_space(8.0);
    filter(ui, state, view);
    ui.add_space(4.0);

    let (audio, data) = view.list.shown(state);
    let scroll = std::mem::take(&mut view.list.scroll);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if audio.is_empty() && data.is_empty() {
            ui.vertical_centered(|ui| ui.weak("nothing matches the filter"));
        }
        for component in &audio {
            let dl = state.pad.get(&component.id.scid);
            let dl = dl.and_then(|p| p.dl.as_ref()).map(|dl| dl.decode_label());
            row(
                ui,
                component,
                &dl.unwrap_or_default(),
                state,
                view,
                commands,
                scroll,
            );
        }
        if data.is_empty() {
            return;
        }
        let open = view.list.data_open();
        if group(ui, &format!("Data ({})", data.len()), open).clicked() {
            view.list.data_closed = !view.list.data_closed;
        }
        for component in data.iter().filter(|_| open) {
            let content = match component.user_apps() {
                apps if apps.is_empty() => component.format(),
                apps => apps,
            };
            row(ui, component, &content, state, view, commands, scroll);
        }
    });
}

fn filter(ui: &mut Ui, state: &State, view: &mut View) {
    let edit = TextEdit::singleline(&mut view.list.filter)
        .hint_text("Filter services")
        .margin(vec2(8.0, 5.0))
        .desired_width(f32::INFINITY);
    let response = ui.add(edit);
    if ui.input_mut(|i| i.consume_shortcut(&FIND)) {
        response.request_focus();
    }
    if response.lost_focus() {
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape {
            view.list.filter.clear();
        }
        let (audio, data) = view.list.shown(state);
        if let Some(first) = audio.first().or(data.first()).filter(|_| enter) {
            view.selected = Some(first.id);
        }
    }
    response.on_hover_text("Label or SId. Enter selects the first one, Escape clears.");
}

fn row(
    ui: &mut Ui,
    component: &Component,
    subtitle: &str,
    state: &State,
    view: &mut View,
    commands: &mut Vec<Command>,
    scroll: bool,
) {
    let id = component.id;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            if component.is_audio() {
                play_button(ui, id, state, view, commands);
            } else {
                ui.allocate_exact_size(BUTTON, Sense::hover());
            }
            logo(ui, state, &mut view.textures, component, LOGO_SIZE);
            let selected = view.selected == Some(id);
            let response = entry(ui, component.label, subtitle, selected);
            if scroll && selected {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                view.selected = Some(id);
            }
            if response.double_clicked() && component.is_audio() {
                commands.push(Command::Play(id));
            }
        });
    });
}

fn play_button(
    ui: &mut Ui,
    id: ComponentId,
    state: &State,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    let playing = state.playing == Some(id);
    let (icon, name, color) = if playing {
        let live = theme::live(ui.visuals());
        (Icon::Stop, "Stop", Some(live))
    } else {
        (Icon::Play, "Play", None)
    };
    if icon_button(ui, icon, name, BUTTON, color).clicked() {
        view.selected = Some(id);
        commands.push(if playing {
            Command::Stop
        } else {
            Command::Play(id)
        });
    }
}

/// Title of a group that can be closed.
fn group(ui: &mut Ui, title: &str, open: bool) -> Response {
    let size = vec2(ui.available_width(), 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    let icon = if open { Icon::Down } else { Icon::Right };
    let color = ui.visuals().weak_text_color();
    let place = egui::Rect::from_center_size(rect.left_center() + vec2(8.0, 0.0), vec2(10.0, 10.0));
    icons::paint(ui.painter(), place, icon, 9.0, color);
    let text = rect.with_min_x(rect.left() + 20.0);
    let builder = UiBuilder::new()
        .max_rect(text)
        .layout(Layout::left_to_right(Align::Center));
    caption(&mut ui.new_child(builder), title);
    response
}

/// Selectable label with a second, smaller line.
pub fn entry(ui: &mut Ui, title: &str, subtitle: &str, selected: bool) -> Response {
    let size = vec2(ui.available_width(), LOGO_SIZE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, title));

    row_background(
        ui,
        rect,
        selected,
        response.hovered() || response.has_focus(),
    );
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(10.0, 0.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    ui.spacing_mut().item_spacing.y = 0.0;
    for text in [
        strong(title),
        RichText::new(subtitle.replace(['\n', '\r'], " "))
            .small()
            .weak(),
    ] {
        ui.add(Label::new(text).selectable(false).truncate());
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use dablib::dab::Transport;
    use dablib::dab::bus::DabEvent;
    use edinburgh_app_core::testing::ensemble;

    /// Audio services 5 and 7, data service 6.
    fn state() -> State {
        let mut ensemble = ensemble(0x4001, &[(0x4f01, 5), (0x4f02, 6), (0x4f03, 7)]);
        let data = ensemble.services.iter_mut().find(|s| s.sid == 0x4f02);
        data.unwrap().components[0].transport = Transport::StreamData;
        let mut state = State::default();
        state.apply(DabEvent::EnsembleUpdated(ensemble));
        state
    }

    fn filtered(filter: &str) -> ServiceList {
        ServiceList {
            filter: filter.into(),
            ..Default::default()
        }
    }

    #[test]
    fn filters_by_label_and_sid_and_separates_data() {
        let state = state();
        let count = |filter| {
            let (audio, data) = filtered(filter).shown(&state);
            (audio.len(), data.len())
        };
        assert_eq!(count(""), (2, 1));
        assert_eq!(count(" SERVICE "), (2, 1));
        assert_eq!(count("4F03"), (1, 0));
        assert_eq!(count("0x4f02"), (0, 1));
        assert_eq!(count("other"), (0, 0));
    }

    #[test]
    fn selects_in_the_order_shown() {
        let state = state();
        let order = |mut list: ServiceList| {
            let mut selected = None;
            [(); 4].map(|()| {
                selected = list.select(&state, selected, false);
                selected.map(|id| id.scid)
            })
        };
        assert_eq!(order(filtered("")), [Some(5), Some(7), Some(6), Some(6)]);
        let mut closed = filtered("");
        closed.data_closed = true;
        assert_eq!(order(closed), [Some(5), Some(7), Some(7), Some(7)]);
        assert_eq!(order(filtered("4f03")), [Some(7); 4]);
        // nothing shown: the selection stays
        let selected = state.components().first().map(|c| c.id);
        assert_eq!(filtered("x").select(&state, selected, true), selected);
    }
}
