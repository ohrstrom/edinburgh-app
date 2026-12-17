//! Addresses used before: kept automatically, with a name and a service to start with if wanted.

use egui::{
    Align, Label, Layout, RichText, Role, Sense, TextEdit, Ui, UiBuilder, WidgetInfo, vec2,
};
use serde::{Deserialize, Serialize};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::format::clock;
use edinburgh_app_core::model::{Link, State};

use super::icons::Icon;
use super::widgets::{badge, caption, card, icon_button, row_background, strong};
use super::{Page, Tab, View};

/// Without the starred ones.
const MAX_RECENT: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub addr: String,
    /// Given by the user.
    pub name: String,
    pub starred: bool,
    /// SId and label of the service to play after connecting.
    pub start: Option<(u32, String)>,
    /// The ensemble received last.
    pub eid: Option<u16>,
    pub label: String,
    /// Unix time
    pub used: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Connections {
    pub list: Vec<Connection>,
    pub reconnect: bool,
    /// Connect to the last address when the application starts.
    pub on_start: bool,
}

impl Default for Connections {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            reconnect: true,
            on_start: false,
        }
    }
}

impl Connections {
    /// Only sources that delivered an ensemble are kept, not mistyped addresses.
    pub fn remember(&mut self, state: &State, now: i64) {
        let ensemble = match &state.ensemble {
            Some(ensemble) if state.link == Link::Connected && ensemble.complete => ensemble,
            _ => return,
        };
        let label = ensemble.label.clone().unwrap_or_default();
        if let Some(known) = self.list.iter_mut().find(|c| c.addr == state.addr) {
            known.eid = ensemble.eid;
            known.label = label;
            known.used = now;
        } else {
            self.list.push(Connection {
                addr: state.addr.clone(),
                name: String::new(),
                starred: false,
                start: None,
                eid: ensemble.eid,
                label,
                used: now,
            });
        }
        let oldest = self.list.iter().filter(|c| !c.starred).map(|c| c.used);
        if oldest.clone().count() > MAX_RECENT {
            let oldest = oldest.min();
            self.list.retain(|c| c.starred || Some(c.used) != oldest);
        }
    }

    /// Starred ones first, then the latest.
    pub fn order(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.list.len()).collect();
        order.sort_by_key(|&n| {
            let connection = &self.list[n];
            // the one in use changes all the time
            (!connection.starred, -(connection.used / 60), n)
        });
        order
    }

    /// Connect, with the service to start with.
    pub fn connect(&self, addr: &str) -> Command {
        let known = self.list.iter().find(|c| c.addr == addr);
        Command::Tune {
            addr: addr.to_owned(),
            sid: known.and_then(|c| c.start.as_ref()).map(|(sid, _)| *sid),
        }
    }
}

impl Connection {
    pub fn title(&self) -> &str {
        [&self.name, &self.label, &self.addr]
            .into_iter()
            .find(|text| !text.is_empty())
            .map_or("", |text| text)
    }
}

/// The connections used last, for the popup of the top bar.
pub fn menu(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    const MAX: usize = 8;
    let mut chosen = None;
    let others = view.connections.order().into_iter();
    let others = others.filter(|n| {
        let addr = &view.connections.list[*n].addr;
        state.link == Link::Disconnected || *addr != state.addr
    });
    for (position, n) in others.take(MAX).enumerate() {
        if position == 0 {
            ui.add_space(6.0);
            caption(ui, "Recent");
        }
        let connection = &view.connections.list[n];
        let size = vec2(ui.available_width(), 40.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let name = connection.title();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        row_background(ui, rect, false, response.hovered());
        let builder = UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 3.0)));
        ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(Label::new(strong(name)).selectable(false).truncate());
            let addr = RichText::new(&connection.addr).small().weak();
            ui.add(Label::new(addr).selectable(false).truncate());
        });
        if response.clicked() {
            chosen = Some(connection.addr.clone());
        }
    }
    if let Some(addr) = chosen {
        commands.push(view.connections.connect(&addr));
        view.addr = addr;
        view.page = Page::Receiver;
        ui.close();
    }
}

pub fn show(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    card(ui, "Connections", |ui| {
        ui.horizontal(|ui| {
            let reconnect = &mut view.connections.reconnect;
            if ui
                .checkbox(reconnect, "Reconnect automatically")
                .on_hover_text("After a source that was working is lost")
                .changed()
            {
                commands.push(Command::Reconnect(*reconnect));
            }
            ui.checkbox(
                &mut view.connections.on_start,
                "Connect to the last one on start",
            );
        });
        if view.connections.list.is_empty() {
            ui.weak("Sources are added here once they delivered an ensemble.");
        }
        let mut removed = None;
        for n in view.connections.order() {
            let addr = view.connections.list[n].addr.clone();
            ui.push_id(&addr, |ui| {
                if row(ui, state, view, commands, n) {
                    removed = Some(n);
                }
            });
        }
        if let Some(n) = removed {
            view.connections.list.remove(n);
        }
    });
}

/// For the source in use, in a layout from right to left.
pub fn disconnect(ui: &mut Ui, state: &State, commands: &mut Vec<Command>) {
    if ui.button("Disconnect").clicked() {
        commands.push(Command::Disconnect);
    }
    ui.weak(match state.link {
        Link::Connecting => "connecting…",
        _ => "connected",
    });
}

/// Returns true if the entry is to be removed.
fn row(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>, n: usize) -> bool {
    let mut removed = false;
    let mut chosen = None;
    let connection = &mut view.connections.list[n];
    let connected = state.link != Link::Disconnected && state.addr == connection.addr;
    ui.horizontal(|ui| {
        let (star, hint) = if connection.starred {
            (Icon::StarFilled, "Remove the star")
        } else {
            (Icon::Star, "Keep at the top")
        };
        let size = vec2(28.0, 28.0);
        if icon_button(ui, star, hint, size, None).clicked() {
            connection.starred = !connection.starred;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button("Edit", |ui| {
                let name = TextEdit::singleline(&mut connection.name)
                    .hint_text("Name")
                    .margin(vec2(8.0, 5.0));
                ui.add(name);
                let playing = state.playing.filter(|_| connected);
                if let Some(playing) = playing.and_then(|id| state.component(id)) {
                    let text = format!("Always start with {}", playing.label);
                    if ui.button(text).clicked() {
                        connection.start = Some((playing.id.sid, playing.label.to_owned()));
                        ui.close();
                    }
                }
                if connection.start.is_some() {
                    if ui.button("Start without a service").clicked() {
                        connection.start = None;
                        ui.close();
                    }
                } else if playing.is_none() {
                    ui.weak("Play a service of this source\nto always start with it.");
                }
                if ui.button("Remove").clicked() {
                    removed = true;
                    ui.close();
                }
            });
            if connected {
                disconnect(ui, state, commands);
            } else {
                if ui.button("Connect").clicked() {
                    chosen = Some(connection.addr.clone());
                }
                ui.weak(clock(connection.used));
            }
            // the address is cut off if there is not enough room
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(strong(connection.title()));
                if let Some(eid) = connection.eid {
                    badge(ui, format!("EId 0x{eid:04X}"));
                }
                if let Some((_, label)) = &connection.start {
                    badge(ui, format!("starts with {label}"));
                }
                if connection.title() != connection.addr {
                    ui.add(Label::new(RichText::new(&connection.addr).weak()).truncate());
                }
            });
        });
    });
    if let Some(addr) = chosen {
        commands.push(view.connections.connect(&addr));
        view.addr = addr;
        view.open(Tab::Service);
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use edinburgh_app_core::testing::ensemble;

    fn state(addr: &str) -> State {
        let mut state = State::default();
        state.link = Link::Connected;
        state.addr = addr.into();
        state.ensemble = Some(ensemble(0x4001, &[(0x4f01, 5)]));
        state
    }

    #[test]
    fn keeps_starred_and_recent_connections() {
        let mut connections = Connections::default();
        connections.remember(&State::default(), 0);
        assert!(connections.list.is_empty());

        connections.remember(&state("first:1"), 60);
        connections.list[0].starred = true;
        connections.list[0].start = Some((0x4f01, "Service".into()));
        for n in 0..MAX_RECENT as i64 + 1 {
            connections.remember(&state(&format!("host:{n}")), 120 + n * 60);
        }
        connections.remember(&state("host:1"), 6000);

        let addrs: Vec<_> = connections
            .order()
            .into_iter()
            .map(|n| connections.list[n].addr.as_str())
            .collect();
        assert_eq!(addrs.len(), MAX_RECENT + 1);
        assert_eq!(addrs[..3], ["first:1", "host:1", "host:20"]);
        assert!(!addrs.contains(&"host:0"));

        let sid = |addr| match connections.connect(addr) {
            Command::Tune { sid, .. } => sid,
            _ => unreachable!(),
        };
        assert_eq!((sid("first:1"), sid("host:1")), (Some(0x4f01), None));
    }
}
