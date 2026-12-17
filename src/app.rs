//! The eframe application: owns the backend and the view state, and lays out the panels.

use std::time::Duration;

use egui::{CentralPanel, Frame, Key, Margin, Panel};

use crate::ui::connections::Connections;
use crate::ui::update::UpdateView;
use crate::ui::{
    Page, Tab, View, audio, detail, directory, ensemble, header, log, player, recorder, services,
    signalling, spi, theme, widgets,
};
use edinburgh_app_core::backend::{Backend, Command};
use edinburgh_app_core::cli::Startup;
use edinburgh_app_core::format::now;
use edinburgh_app_core::model::State;
use edinburgh_app_core::recorder::Recording;
use edinburgh_app_core::update::{Activity, Request, Updater};

const DEFAULT_ADDR: &str = "edi-proxy-1.digris.net:8112";
const STORAGE_ADDR: &str = "addr";
const STORAGE_VOLUME: &str = "volume";
const STORAGE_RECORDER: &str = "recorder";
const STORAGE_CONNECTIONS: &str = "connections";
const STORAGE_SCAN_TARGETS: &str = "scan_targets";
const STORAGE_SCAN_FOUND: &str = "scan_found";
const STORAGE_UPDATES: &str = "updates";
/// Upper limit for the repaint rate caused by received data.
const REPAINT_INTERVAL: Duration = Duration::from_millis(50);
/// While level meters are animated.
const METER_INTERVAL: Duration = Duration::from_millis(33);

pub struct GuiApp {
    backend: Backend,
    updater: Updater,
    view: View,
}

impl GuiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        Startup { config, addr }: Startup,
    ) -> Result<Self, std::io::Error> {
        theme::setup(&cc.egui_ctx);
        let stored = |key| cc.storage.and_then(|s| s.get_string(key));
        let connections: Connections = load(cc.storage, STORAGE_CONNECTIONS);
        let view = View {
            addr: addr
                .clone()
                .or_else(|| stored(STORAGE_ADDR))
                .unwrap_or_else(|| DEFAULT_ADDR.into()),
            volume: stored(STORAGE_VOLUME)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| (0.0..=1.0).contains(v))
                .unwrap_or(1.0),
            // without an address there is nothing else to show yet
            page: if addr.is_some() || connections.on_start {
                Page::Receiver
            } else {
                Page::Directory
            },
            connections,
            recorder: recorder::RecorderView::new(load(cc.storage, STORAGE_RECORDER)),
            directory: directory::Directory::new(load(cc.storage, STORAGE_SCAN_TARGETS)),
            update: UpdateView {
                automatic: stored(STORAGE_UPDATES).is_none_or(|v| v != "false"),
                ..Default::default()
            },
            ..Default::default()
        };

        let backend = {
            let ctx = cc.egui_ctx.clone();
            Backend::spawn(config, move || ctx.request_repaint_after(REPAINT_INTERVAL))?
        };
        backend.state().scan.found = load(cc.storage, STORAGE_SCAN_FOUND);
        backend.send(Command::Volume(view.volume));
        backend.send(Command::Record(view.recorder.settings.clone()));
        backend.send(Command::Reconnect(view.connections.reconnect));
        if let Some(addr) = addr {
            backend.send(Command::Connect(addr));
        } else if view.connections.on_start {
            backend.send(view.connections.connect(&view.addr));
        }
        let updater = {
            let ctx = cc.egui_ctx.clone();
            Updater::spawn(move || ctx.request_repaint())?
        };
        // not while developing
        let automatic = view.update.automatic && !cfg!(debug_assertions);
        updater.send(Request::Automatic(automatic));
        Ok(Self {
            backend,
            updater,
            view,
        })
    }
}

impl eframe::App for GuiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let mut commands = Vec::new();
        self.view.update.status = self.updater.status();
        {
            let mut state = self.backend.state();
            if self.backend.crashed() {
                state.error = Some("The backend crashed, please restart (see log)".into());
            }
            let recording = self.backend.recording();
            show(ui, &mut state, &recording, &mut self.view, &mut commands);
        }
        for command in commands {
            self.backend.send(command);
        }
        if let Some(request) = self.view.update.request.take() {
            self.updater.send(request);
        }
        if self.view.update.status.activity == Activity::Installed {
            // the new version waits for that
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(STORAGE_ADDR, self.view.addr.clone());
        storage.set_string(STORAGE_VOLUME, self.view.volume.to_string());
        storage.set_string(STORAGE_UPDATES, self.view.update.automatic.to_string());
        eframe::set_value(storage, STORAGE_RECORDER, &self.view.recorder.settings);
        eframe::set_value(storage, STORAGE_CONNECTIONS, &self.view.connections);
        eframe::set_value(storage, STORAGE_SCAN_TARGETS, &self.view.directory.targets);
        let found = self.backend.state().scan.found.clone();
        eframe::set_value(storage, STORAGE_SCAN_FOUND, &found);
    }
}

fn load<T: serde::de::DeserializeOwned + Default>(
    storage: Option<&dyn eframe::Storage>,
    key: &str,
) -> T {
    storage
        .and_then(|s| eframe::get_value(s, key))
        .unwrap_or_default()
}

/// The complete UI. Independent of the window and the backend, so tests can run it.
fn show(
    ui: &mut egui::Ui,
    state: &mut State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    let heard = state.heard();
    if heard.is_some() {
        ui.ctx().request_repaint_after(METER_INTERVAL);
    }
    if view.metered != heard {
        view.metered = heard;
        view.meter.reset();
        view.audio = Default::default();
    }
    view.meter.update(&mut state.levels);
    view.audio.update(&mut state.analysis);
    view.selected = state.valid_selection(view.selected);
    view.connections.remember(state, now());
    keyboard(ui.ctx(), state, view, commands);

    let bar = Frame::new()
        .fill(ui.visuals().window_fill)
        .inner_margin(Margin::symmetric(12, 0));
    Panel::top("header")
        .frame(bar)
        .show(ui, |ui| header::show(ui, state, recording, view, commands));
    if let Some(message) = &state.error {
        Panel::top("error").show(ui, |ui| {
            ui.add_space(6.0);
            widgets::error(ui, message);
            ui.add_space(6.0);
        });
    }
    Panel::bottom("status")
        .frame(bar)
        .show(ui, |ui| header::status(ui, state, recording, view));
    Panel::bottom("player")
        .frame(bar)
        .show(ui, |ui| player::show(ui, state, recording, view, commands));
    let margin = Frame::central_panel(ui.style()).inner_margin(12);
    match view.page {
        Page::Receiver => receiver(ui, margin, state, recording, view, commands),
        Page::Directory => {
            CentralPanel::default().frame(margin).show(ui, |ui| {
                directory::show(ui, state, recording, view, commands)
            });
        }
        Page::Recorder => {
            CentralPanel::default().frame(margin).show(ui, |ui| {
                recorder::show(ui, state, recording, view, commands)
            });
        }
        Page::Log => {
            CentralPanel::default()
                .frame(margin)
                .show(ui, |ui| log::show(ui, &mut view.log));
        }
    }
    let monitored = std::mem::take(&mut view.tiles_shown);
    if view.monitored != monitored {
        view.monitored = monitored;
        commands.push(Command::Monitor(monitored));
    }
    if monitored {
        ui.ctx().request_repaint_after(METER_INTERVAL);
    }
    view.typing = ui.ctx().text_edit_focused();
    view.textures.remove_unused();
}

/// The services at the left, the tabs at the right.
fn receiver(
    ui: &mut egui::Ui,
    margin: Frame,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    Panel::left("services")
        .default_size(300.0)
        .min_size(200.0)
        .show(ui, |ui| services::show(ui, state, view, commands));
    CentralPanel::default().frame(margin).show(ui, |ui| {
        let tabs = [
            (Tab::Service, "Service"),
            (Tab::Ensemble, "Ensemble"),
            (Tab::Audio, "Audio"),
            (Tab::Signalling, "Signalling"),
            (Tab::Spi, "SPI"),
        ];
        widgets::segmented(ui, &mut view.tab, &tabs);
        ui.add_space(4.0);
        match view.tab {
            Tab::Service => detail::show(ui, state, view, commands),
            Tab::Audio => audio::show(ui, state, view, commands),
            Tab::Ensemble => ensemble::show(ui, state, recording, view, commands, false),
            Tab::Signalling => signalling::show(ui, state),
            Tab::Spi => spi::show(ui, state, view),
        }
    });
}

/// As in the TUI: up / down selects, Enter plays. Escape stops.
fn keyboard(ctx: &egui::Context, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    // a focused widget (button, text field) or the enlarged slide handles the keys itself
    if view.typing || view.slide.is_some() || ctx.memory(|m| m.focused().is_some()) {
        return;
    }
    let (up, down, enter, escape) = ctx.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Escape),
        )
    });
    if up || down {
        view.selected = view.list.select(state, view.selected, up);
    }
    let playable = |id: &_| state.component(*id).is_some_and(|c| c.is_audio());
    if let Some(id) = view.selected.filter(playable).filter(|_| enter) {
        commands.push(Command::Play(id));
    }
    if escape {
        commands.push(Command::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::spi::Section;
    use dablib::dab::bus::DabEvent;
    use dablib::dab::spi::{SpiCarouselStatus, SpiRawObject};
    use edinburgh_app_core::format::now;
    use edinburgh_app_core::testing::{ensemble, schedule};

    fn run(state: &mut State, view: &mut View, key: Option<Key>) -> Vec<Command> {
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let mut commands = Vec::new();
        let mut input = egui::RawInput::default();
        if let Some(key) = key {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            });
        }
        let mut output = ctx.run_ui(input, |ui| {
            show(ui, state, &Recording::default(), view, &mut commands)
        });
        // nothing is painted
        output.textures_delta.clear();
        commands
    }

    #[test]
    fn renders_every_tab_with_and_without_an_ensemble() {
        let mut state = State::default();
        let mut view = View::default();
        for _ in 0..2 {
            for tab in [
                Tab::Service,
                Tab::Audio,
                Tab::Ensemble,
                Tab::Ensemble,
                Tab::Signalling,
                Tab::Spi,
            ] {
                // the services as a table, too
                view.services = match (view.tab, tab) {
                    (Tab::Ensemble, Tab::Ensemble) => ensemble::Services::Table,
                    _ => ensemble::Services::Tiles,
                };
                view.tab = tab;
                run(&mut state, &mut view, None);
            }
            for page in [Page::Directory, Page::Recorder, Page::Log, Page::Receiver] {
                view.page = page;
                run(&mut state, &mut view, None);
            }
            state.apply(DabEvent::EnsembleUpdated(ensemble(0x4001, &[(0x4f01, 5)])));
        }
        assert_eq!(view.selected.unwrap().scid, 5);
    }

    #[test]
    fn renders_spi_and_follows_the_selected_service() {
        let mut state = State::default();
        let services = [(0x4f01, 5), (0x4f02, 6)];
        let mut ensemble = ensemble(0x4001, &services);
        ensemble.ecc = Some(0xe1);
        state.apply(DabEvent::EnsembleUpdated(ensemble));
        state.apply(DabEvent::SpiCarouselStatusUpdated(SpiCarouselStatus {
            scid: 30,
            address: 1,
            objects: 1,
            received: 1,
            invalid: 0,
        }));
        state.apply(DabEvent::SpiRawObjectReceived(SpiRawObject {
            scid: 30,
            address: 1,
            transport_id: 7,
            content_name: None,
            content_type: "7/0".into(),
            body: vec![3, 0],
        }));
        let programmes = [(now() - 60, 3600, "On air"), (now() + 3540, 600, "Next")];
        let schedule = schedule(0x4f02, &programmes);
        state.apply(DabEvent::SpiProgrammeInformationReceived(schedule));

        let mut view = View {
            tab: Tab::Spi,
            ..Default::default()
        };
        view.spi.object = Some(7);
        for section in [Section::Services, Section::Schedule, Section::Objects] {
            view.spi.section = section;
            for hex in [false, true] {
                view.spi.hex = hex;
                run(&mut state, &mut view, None);
            }
        }
        assert_eq!(view.spi.service, Some((0xe1, 0x4f01)));
        run(&mut state, &mut view, Some(Key::ArrowDown));
        run(&mut state, &mut view, None);
        assert_eq!(view.spi.service, Some((0xe1, 0x4f02)));
    }

    #[test]
    fn selects_and_plays_with_the_keyboard() {
        let mut state = State::default();
        let mut view = View::default();
        assert!(run(&mut state, &mut view, Some(Key::ArrowDown)).is_empty());
        let services = [(0x4f01, 5), (0x4f02, 6)];
        state.apply(DabEvent::EnsembleUpdated(ensemble(0x4001, &services)));
        run(&mut state, &mut view, Some(Key::ArrowDown));
        assert_eq!(view.selected.unwrap().scid, 6);
        let commands = run(&mut state, &mut view, Some(Key::Enter));
        assert!(matches!(commands[..], [Command::Play(id)] if id.scid == 6));
    }

    #[test]
    fn escape_leaves_a_text_field_before_it_stops() {
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let (mut state, mut view) = (State::default(), View::default());
        let mut press = |key, modifiers| {
            let mut commands = Vec::new();
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let recording = Recording::default();
                show(ui, &mut state, &recording, &mut view, &mut commands);
            });
            output.textures_delta.clear();
            commands.iter().any(|c| matches!(c, Command::Stop))
        };
        press(Key::K, egui::Modifiers::COMMAND);
        press(Key::A, egui::Modifiers::NONE);
        assert!(!press(Key::Escape, egui::Modifiers::NONE));
        assert!(press(Key::Escape, egui::Modifiers::NONE));
    }

    #[test]
    fn directory_has_the_connected_ensemble() {
        use edinburgh_app_core::scan::{Endpoint, Found};
        let found = |port| Found {
            endpoint: Endpoint {
                host: "host".into(),
                port,
            },
            eid: 0x4001,
            label: "Mux".into(),
            cus: 864,
            services: Vec::new(),
            reachable: true,
        };
        let mut state = State::default();
        state.scan.found = vec![found(8101), found(8102)];
        let mut view = View {
            page: Page::Directory,
            ..Default::default()
        };
        let monitors = |commands: Vec<Command>| {
            let mut commands = commands.into_iter();
            commands.find_map(|c| match c {
                Command::Monitor(monitor) => Some(monitor),
                _ => None,
            })
        };
        assert_eq!(monitors(run(&mut state, &mut view, None)), None);
        state.link = edinburgh_app_core::model::Link::Connected;
        state.addr = "host:8102".into();
        state.apply(DabEvent::EnsembleUpdated(ensemble(0x4001, &[(0x4f01, 5)])));
        assert_eq!(monitors(run(&mut state, &mut view, None)), Some(true));
        view.services = ensemble::Services::Table;
        assert_eq!(monitors(run(&mut state, &mut view, None)), Some(false));
    }

    #[derive(Default)]
    struct Memory(std::collections::HashMap<String, String>);

    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn stores_scan_targets_and_results() {
        use edinburgh_app_core::scan::{Endpoint, Found, FoundService, ScanTarget};
        let targets: Vec<ScanTarget> = vec!["host:8101-8104".parse().unwrap()];
        let found = vec![Found {
            endpoint: Endpoint {
                host: "host".into(),
                port: 8101,
            },
            eid: 0x4001,
            label: "Müx \"1\"".into(),
            cus: 864,
            services: vec![FoundService {
                sid: 0x4f01,
                label: "Service".into(),
                audio: true,
            }],
            reachable: false,
        }];
        let mut storage = Memory::default();
        eframe::set_value(&mut storage, STORAGE_SCAN_TARGETS, &targets);
        eframe::set_value(&mut storage, STORAGE_SCAN_FOUND, &found);
        assert_eq!(
            load::<Vec<ScanTarget>>(Some(&storage), STORAGE_SCAN_TARGETS),
            targets
        );
        assert_eq!(
            load::<Vec<Found>>(Some(&storage), STORAGE_SCAN_FOUND),
            found
        );
        assert!(load::<Vec<Found>>(Some(&Memory::default()), STORAGE_SCAN_FOUND).is_empty());
    }
}
