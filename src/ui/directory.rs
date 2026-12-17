//! Ensembles found by scanning hosts and port ranges: connect, or play one of their services.

use egui::{Align, CollapsingHeader, Key, Layout, ScrollArea, TextEdit, Ui, vec2};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::model::{Link, State};
use edinburgh_app_core::recorder::Recording;
use edinburgh_app_core::scan::{Endpoint, Found, FoundService, Scan, ScanTarget};

use super::widgets::{badge, card, error, primary_button, progress, strong};
use super::{Tab, View, connections, ensemble};

/// Connections and targets are next to each other from this width on.
const TWO_COLUMNS: f32 = 1100.0;

#[derive(Default)]
pub struct Directory {
    pub targets: Vec<ScanTarget>,
    input: String,
    error: Option<String>,
    filter: String,
}

impl Directory {
    pub fn new(targets: Vec<ScanTarget>) -> Self {
        Self {
            targets,
            ..Default::default()
        }
    }
}

pub fn show(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let columns = if ui.available_width() < TWO_COLUMNS {
            1
        } else {
            2
        };
        ui.columns(columns, |columns| {
            connections::show(&mut columns[0], state, view, commands);
            card(&mut columns[columns.len() - 1], "Scan targets", |ui| {
                targets(ui, &state.scan, &mut view.directory, commands);
            });
        });
        let connected = unlisted(state);
        if state.scan.found.is_empty() && connected.is_none() {
            ui.add_space(16.0);
            let hint = if state.scan.running {
                "scanning…"
            } else if view.directory.targets.is_empty() {
                "Add a host with a port or a range of ports to find ensembles."
            } else {
                "no ensembles found yet"
            };
            ui.vertical_centered(|ui| ui.weak(hint));
            return;
        }
        ui.add_space(8.0);
        let filter = TextEdit::singleline(&mut view.directory.filter)
            .hint_text("Filter ensembles and services")
            .margin(vec2(8.0, 5.0))
            .desired_width(260.0);
        ui.add(filter);

        let filter = view.directory.filter.trim().to_lowercase();
        let mut shown = false;
        for found in connected.iter().chain(&state.scan.found) {
            if let Some(services) = matching(found, &filter) {
                shown = true;
                let open = !filter.is_empty();
                card(ui, "", |ui| {
                    entry(ui, state, recording, view, commands, found, &services, open);
                });
            }
        }
        if !shown {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| ui.weak("nothing matches the filter"));
        }
    });
}

fn targets(ui: &mut Ui, scan: &Scan, directory: &mut Directory, commands: &mut Vec<Command>) {
    ui.horizontal_wrapped(|ui| {
        let input = TextEdit::singleline(&mut directory.input)
            .hint_text("host:port or host:first-last")
            .margin(vec2(8.0, 5.0))
            .desired_width(260.0);
        let input = ui.add(input);
        let submitted = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if input.changed() {
            directory.error = None;
        }
        if ui.button("Add").clicked() || submitted {
            match directory.input.parse::<ScanTarget>() {
                Ok(target) => {
                    if !directory.targets.contains(&target) {
                        directory.targets.push(target);
                    }
                    directory.input.clear();
                    directory.error = None;
                }
                Err(message) => directory.error = Some(message),
            }
        }
        if scan.running {
            if ui.button("Stop").clicked() {
                commands.push(Command::StopScan);
            }
            progress(ui, scan.done, scan.total);
            ui.weak(format!("{} / {}", scan.done, scan.total));
        } else if primary_button(ui, "Scan all", !directory.targets.is_empty()).clicked() {
            commands.push(Command::Scan(directory.targets.clone()));
        }
    });
    if let Some(message) = &directory.error {
        error(ui, message);
    }

    let mut removed = None;
    for (n, target) in directory.targets.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.monospace(target.to_string());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Remove").clicked() {
                    removed = Some(n);
                }
                let button = ui.add_enabled(!scan.running, egui::Button::new("Scan"));
                if button.clicked() {
                    commands.push(Command::Scan(vec![target.clone()]));
                }
            });
        });
    }
    if let Some(n) = removed {
        commands.push(Command::ForgetScan(directory.targets.remove(n)));
    }
}

/// The connected ensemble, if the scan did not find it.
fn unlisted(state: &State) -> Option<Found> {
    let ensemble = state.ensemble.as_ref()?;
    let endpoint: Endpoint = state.addr.parse().ok()?;
    let listed = state.scan.found.iter().any(|f| f.endpoint == endpoint);
    (state.link != Link::Disconnected && !listed)
        .then(|| Found::new(endpoint, ensemble))
        .flatten()
}

/// The services to show, or None if neither the ensemble nor a service matches.
fn matching<'a>(found: &'a Found, filter: &str) -> Option<Vec<&'a FoundService>> {
    let matches = |text: &str| text.to_lowercase().contains(filter);
    if matches(&found.label)
        || matches(&format!("{:04x}", found.eid))
        || matches(&found.endpoint.to_string())
    {
        return Some(found.services.iter().collect());
    }
    let services: Vec<_> = found
        .services
        .iter()
        .filter(|s| matches(&s.label) || matches(&format!("{:04x}", s.sid)))
        .collect();
    (!services.is_empty()).then_some(services)
}

/// The connected ensemble with everything, the others with what is known from the last time.
#[allow(clippy::too_many_arguments)]
fn entry(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
    found: &Found,
    services: &[&FoundService],
    open: bool,
) {
    let addr = found.endpoint.to_string();
    let connected = state.link != Link::Disconnected && state.addr == addr;

    ui.horizontal(|ui| {
        ui.label(strong(&found.label));
        ui.weak(&addr);
        badge(ui, format!("EId 0x{:04X}", found.eid));
        badge(ui, format!("{} CU", found.cus));
        if !found.reachable {
            let color = ui.visuals().error_fg_color;
            ui.colored_label(color, "not found by the last scan");
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if connected {
                connections::disconnect(ui, state, commands);
            } else if ui.button("Connect").clicked() {
                // stays here, the ensemble is shown as soon as it is received
                view.addr.clone_from(&addr);
                commands.push(Command::Tune {
                    addr: addr.clone(),
                    sid: None,
                });
            }
        });
    });
    // with only some of the services matching the filter, the list shows which
    let all = services.len() == found.services.len();
    if connected && state.ensemble.is_some() && all {
        ensemble::show(ui, state, recording, view, commands, true);
        return;
    }
    let known = state.scan.ensembles.get(&found.endpoint).filter(|_| all);
    CollapsingHeader::new(format!("{} services", services.len()))
        .id_salt(&addr)
        .open(open.then_some(true))
        .show(ui, |ui| {
            if let Some(ensemble) = known {
                let state = state.offline(ensemble.clone());
                ui.push_id(&addr, |ui| {
                    offline(ui, &state, recording, view, commands, &addr);
                });
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for service in services {
                    let button = ui.add_enabled(service.audio, egui::Button::new(&service.label));
                    if button
                        .on_hover_text(format!("SId 0x{:04X}", service.sid))
                        .clicked()
                    {
                        view.addr.clone_from(&addr);
                        view.open(Tab::Service);
                        commands.push(Command::Tune {
                            addr: addr.clone(),
                            sid: Some(service.sid),
                        });
                    }
                }
            });
        });
}

/// The panel of the Ensemble tab. Playing a service connects first, the selection is not changed.
fn offline(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
    addr: &str,
) {
    let selected = view.selected.take();
    let mut requested = Vec::new();
    ensemble::show(ui, state, recording, view, &mut requested, true);
    view.selected = selected;
    for command in requested {
        if let Command::Play(id) = command {
            addr.clone_into(&mut view.addr);
            commands.push(Command::Tune {
                addr: addr.to_owned(),
                sid: Some(id.sid),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use edinburgh_app_core::testing::ensemble;

    #[test]
    fn lists_the_connected_ensemble_if_it_was_not_found() {
        let mut state = State::default();
        state.addr = "host:8101".into();
        assert_eq!(unlisted(&state), None);
        state.link = Link::Connected;
        state.ensemble = Some(ensemble(0x4001, &[(0x4f01, 5)]));
        let found = unlisted(&state).unwrap();
        assert_eq!((found.eid, found.services.len()), (0x4001, 1));
        state.scan.found.push(found);
        assert_eq!(unlisted(&state), None);
    }

    #[test]
    fn plays_a_service_of_an_ensemble_that_is_not_connected() {
        let mut state = State::default();
        let endpoint: Endpoint = "host:8101".parse().unwrap();
        let ensemble = ensemble(0x4001, &[(0x4f01, 5)]);
        let found = Found::new(endpoint.clone(), &ensemble).unwrap();
        state.scan.found.push(found);
        state.scan.ensembles.insert(endpoint, ensemble);
        let mut view = View::default();
        // opens the list of services
        view.directory.filter = "ensemble".into();

        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut commands = Vec::new();
        let mut frame = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(900.0, 900.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                show(ui, &state, &Recording::default(), &mut view, &mut commands);
            });
            output.textures_delta.clear();
        };
        // a double click at every height, one of them is on the tile
        for n in 0..45 {
            let pos = egui::pos2(150.0, n as f32 * 20.0);
            let start = f64::from(n) * 2.0;
            frame(start, vec![egui::Event::PointerMoved(pos)]);
            for step in 1..=4 {
                let event = egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: step % 2 == 1,
                    modifiers: Default::default(),
                };
                frame(start + f64::from(step) * 0.05, vec![event]);
            }
        }
        let tuned = commands.iter().find_map(|c| match c {
            Command::Tune { addr, sid } => Some((addr.as_str(), *sid)),
            _ => None,
        });
        assert_eq!(tuned, Some(("host:8101", Some(0x4f01))));
        // there are no levels to show, and it is not the ensemble of the selection
        assert!(!view.tiles_shown && view.meters.is_empty());
        assert_eq!(view.selected, None);
    }

    #[test]
    fn filters_by_ensemble_or_service() {
        let service = |sid, label: &str| FoundService {
            sid,
            label: label.into(),
            audio: true,
        };
        let found = Found {
            endpoint: Endpoint {
                host: "host".into(),
                port: 8101,
            },
            eid: 0x4001,
            label: "Mux".into(),
            cus: 0,
            services: vec![service(0x4f01, "Rock"), service(0x4f02, "Jazz")],
            reachable: true,
        };
        let count = |filter| matching(&found, filter).map(|s| s.len());
        assert_eq!(count(""), Some(2));
        assert_eq!(count("mux"), Some(2));
        assert_eq!(count("8101"), Some(2));
        assert_eq!(count("jazz"), Some(1));
        assert_eq!(count("4f01"), Some(1));
        assert_eq!(count("news"), None);
    }
}
