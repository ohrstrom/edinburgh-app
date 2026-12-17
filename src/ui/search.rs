//! Search in the top bar: services and ensembles, received now or found by earlier scans.

use egui::{
    Align2, FontId, Frame, Id, Key, KeyboardShortcut, Modifiers, Popup, PopupCloseBehavior, Rect,
    Role, ScrollArea, Sense, TextEdit, Ui, WidgetInfo, pos2, vec2,
};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::format::is_address;
use edinburgh_app_core::model::{Link, State};

use super::connections::Connections;
use super::icons::{self, Icon};
use super::widgets::{caption, row_background, segmented};
use super::{Tab, View, initial, theme};

const SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);
/// Results per section, when all are shown and when only one is.
const LIMIT: usize = 6;
const LIMIT_SCOPED: usize = 60;
const ROW_HEIGHT: f32 = 44.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Scope {
    #[default]
    All,
    Services,
    Ensembles,
}

#[derive(Default)]
pub struct Search {
    query: String,
    scope: Scope,
    open: bool,
    /// Position in the list of results.
    marked: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    /// SId
    Service(u32),
    Ensemble,
    /// An address that was typed in.
    Address,
}

#[derive(Clone, Debug)]
struct Hit {
    target: Target,
    title: String,
    /// The ensemble of a service.
    detail: String,
    addr: String,
    /// Received now.
    current: bool,
    reachable: bool,
    /// Lower is better.
    rank: u8,
}

/// How well a text matches all words of the query, which are in lower case. `context` may
/// contribute, but at least one word has to be in the title or the id.
fn rank(words: &[&str], title: &str, id: &str, context: &str) -> Option<u8> {
    let (title, context) = (title.to_lowercase(), context.to_lowercase());
    let id = id.to_lowercase();
    let own = |word: &str| title.contains(word) || id.contains(word);
    let all = words.iter().all(|w| own(w) || context.contains(w));
    if !all || !words.iter().any(|w| own(w)) {
        return None;
    }
    let first = words.first()?;
    Some(if title.starts_with(first) {
        0
    } else if title.split_whitespace().any(|w| w.starts_with(first)) {
        1
    } else {
        2
    })
}

/// Services and ensembles, the best matches first.
fn search(query: &str, state: &State, connections: &Connections) -> (Vec<Hit>, Vec<Hit>) {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let (mut services, mut ensembles) = (Vec::new(), Vec::new());
    if words.is_empty() {
        return (services, ensembles);
    }
    let connected = state.link == Link::Connected;
    let sid_text = |sid: u32| format!("0x{sid:04x}");

    if let Some(ensemble) = state.ensemble.as_ref().filter(|_| connected) {
        let label = ensemble.label.clone().unwrap_or_default();
        let context = format!("{label} {}", state.addr);
        let playable = ensemble.services.iter().filter_map(|s| {
            state
                .primary_audio(s.sid)
                .and(s.label.as_ref().map(|l| (s.sid, l)))
        });
        for (sid, title) in playable {
            if let Some(rank) = rank(&words, title, &sid_text(sid), &context) {
                services.push(Hit {
                    target: Target::Service(sid),
                    title: title.clone(),
                    detail: label.clone(),
                    addr: state.addr.clone(),
                    current: true,
                    reachable: true,
                    rank,
                });
            }
        }
    }
    for found in &state.scan.found {
        let addr = found.endpoint.to_string();
        if connected && addr == state.addr {
            continue;
        }
        let context = format!("{} {addr}", found.label);
        for service in found.services.iter().filter(|s| s.audio) {
            if let Some(rank) = rank(&words, &service.label, &sid_text(service.sid), &context) {
                services.push(Hit {
                    target: Target::Service(service.sid),
                    title: service.label.clone(),
                    detail: format!("{}  ·  {addr}", found.label),
                    addr: addr.clone(),
                    current: false,
                    reachable: found.reachable,
                    rank,
                });
            }
        }
    }

    // label, EId and address, whether the latest scan found it
    let eid = state.ensemble.as_ref().and_then(|e| e.eid);
    let label = state.ensemble.as_ref().and_then(|e| e.label.clone());
    let received = connected.then(|| (label.unwrap_or_default(), eid, state.addr.clone(), true));
    let found = state.scan.found.iter().map(|f| {
        let addr = f.endpoint.to_string();
        (f.label.clone(), Some(f.eid), addr, f.reachable)
    });
    let used = connections.list.iter().map(|c| {
        let title = c.title().to_owned();
        (title, c.eid, c.addr.clone(), true)
    });
    for (title, eid, addr, reachable) in received.into_iter().chain(found).chain(used) {
        let current = connected && addr == state.addr;
        if ensembles.iter().any(|h: &Hit| h.addr == addr) {
            continue;
        }
        let id = eid.map(|eid| format!("0x{eid:04x}")).unwrap_or_default();
        if let Some(rank) = rank(&words, &title, &format!("{id} {addr}"), "") {
            ensembles.push(Hit {
                target: Target::Ensemble,
                title,
                detail: addr.clone(),
                addr,
                current,
                reachable,
                rank,
            });
        }
    }

    for hits in [&mut services, &mut ensembles] {
        hits.sort_by_cached_key(|h| {
            (
                h.rank,
                !h.current,
                !h.reachable,
                h.title.to_lowercase(),
                h.detail.clone(),
            )
        });
    }
    if is_address(&query) && !ensembles.iter().any(|h| h.addr == query) {
        let hit = Hit {
            target: Target::Address,
            title: query.clone(),
            detail: "Connect to this address".into(),
            addr: query,
            current: false,
            reachable: true,
            rank: 0,
        };
        ensembles.insert(0, hit);
    }
    (services, ensembles)
}

/// The connections used before, for an empty query.
fn recent(state: &State, connections: &Connections) -> Vec<Hit> {
    let connected = state.link == Link::Connected;
    let order = connections.order().into_iter().take(LIMIT);
    order
        .map(|n| {
            let connection = &connections.list[n];
            Hit {
                target: Target::Ensemble,
                title: connection.title().to_owned(),
                detail: connection.addr.clone(),
                addr: connection.addr.clone(),
                current: connected && connection.addr == state.addr,
                reachable: true,
                rank: 0,
            }
        })
        .collect()
}

pub fn show(ui: &mut Ui, rect: Rect, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    let id = Id::unique("search");
    if ui.input_mut(|i| i.consume_shortcut(&SHORTCUT)) {
        ui.memory_mut(|m| m.request_focus(id));
        view.search.open = true;
    }
    let focused = ui.memory(|m| m.has_focus(id));
    // before the text field can use them
    let (up, down, enter) = ui.input_mut(|i| {
        let mut pressed = |key| focused && i.consume_key(Modifiers::NONE, key);
        (
            pressed(Key::ArrowUp),
            pressed(Key::ArrowDown),
            pressed(Key::Enter),
        )
    });

    let visuals = ui.visuals().clone();
    let weak = visuals.weak_text_color();
    let edit = TextEdit::singleline(&mut view.search.query)
        .id(id)
        .hint_text("Search services, ensembles")
        .margin(egui::Margin {
            left: 32,
            right: 56,
            top: 7,
            bottom: 7,
        })
        .desired_width(rect.width());
    let response = ui.put(rect, edit);
    let icon = Rect::from_center_size(
        pos2(response.rect.left() + 17.0, response.rect.center().y),
        vec2(20.0, 20.0),
    );
    icons::paint(ui.painter(), icon, Icon::Search, 13.0, weak);
    ui.painter().text(
        response.rect.right_center() - vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        ui.ctx().format_shortcut(&SHORTCUT),
        FontId::proportional(11.5),
        weak,
    );

    if response.gained_focus() || response.changed() {
        view.search.open = true;
    }
    if response.changed() {
        view.search.marked = 0;
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        view.search.open = false;
        view.search.query.clear();
    }
    if !view.search.open {
        return;
    }

    let empty = view.search.query.trim().is_empty();
    let (mut services, mut ensembles) = if empty {
        (Vec::new(), recent(state, &view.connections))
    } else {
        search(&view.search.query, state, &view.connections)
    };
    let counts = (services.len(), ensembles.len());
    match view.search.scope {
        Scope::All => {
            services.truncate(LIMIT);
            ensembles.truncate(LIMIT);
        }
        Scope::Services => {
            services.truncate(LIMIT_SCOPED);
            ensembles.clear();
        }
        Scope::Ensembles => {
            ensembles.truncate(LIMIT_SCOPED);
            services.clear();
        }
    }
    let total = services.len() + ensembles.len();
    let marked = view.search.marked.min(total.saturating_sub(1));
    view.search.marked = match (up, down) {
        (true, _) => marked.saturating_sub(1),
        (_, true) => (marked + 1).min(total.saturating_sub(1)),
        _ => marked,
    };
    let moved = up || down;

    let mut chosen = None;
    let frame = Frame::popup(ui.style())
        .inner_margin(12)
        .stroke((1.0, theme::outline(&visuals)));
    let width = response.rect.width().max(440.0);
    let popup = Popup::from_response(&response)
        .open(true)
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .gap(4.0)
        .width(width)
        .frame(frame)
        .show(|ui| {
            ui.set_width(width - 24.0);
            if !empty {
                let scopes = [
                    (Scope::All, "All"),
                    (Scope::Services, "Services"),
                    (Scope::Ensembles, "Ensembles"),
                ];
                segmented(ui, &mut view.search.scope, &scopes);
            }
            if total == 0 {
                let hint = if empty {
                    "Type the name of a service or ensemble, an SId, or host:port to connect."
                } else if state.scan.found.is_empty() {
                    "No matches. Scan for ensembles in the directory to find their services, too."
                } else {
                    "No matches"
                };
                ui.weak(hint);
                return;
            }
            // the popup is as high as it was in the last frame, which would keep it small
            let height = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 24.0).min(440.0);
            let results = ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height);
            results.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let first = services.len();
                let title = if empty { "Recent" } else { "Ensembles" };
                for (title, hits, offset, count) in [
                    ("Services", &services, 0, counts.0),
                    (title, &ensembles, first, counts.1),
                ] {
                    if hits.is_empty() {
                        continue;
                    }
                    ui.add_space(6.0);
                    if count > hits.len() {
                        caption(ui, &format!("{title} ({} of {count})", hits.len()));
                    } else {
                        caption(ui, title);
                    }
                    for (n, hit) in hits.iter().enumerate() {
                        let marked = view.search.marked == offset + n;
                        let clicked = row(ui, state, view, hit, marked, moved);
                        if clicked || (enter && marked) {
                            chosen = Some(hit.clone());
                        }
                    }
                }
            });
        });

    let inside = popup.is_some_and(|p| p.response.contains_pointer());
    if response.clicked_elsewhere() && !inside {
        view.search.open = false;
    }
    if let Some(hit) = chosen {
        view.search.open = false;
        view.search.query.clear();
        ui.memory_mut(|m| m.surrender_focus(id));
        open(&hit, state, view, commands);
    }
}

fn open(hit: &Hit, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    view.open(match hit.target {
        Target::Service(_) => Tab::Service,
        _ => Tab::Ensemble,
    });
    match hit.target {
        Target::Service(sid) if hit.current => {
            if let Some(id) = state.primary_audio(sid) {
                view.selected = Some(id);
                commands.push(Command::Play(id));
            }
        }
        Target::Service(sid) => {
            view.addr.clone_from(&hit.addr);
            commands.push(Command::Tune {
                addr: hit.addr.clone(),
                sid: Some(sid),
            });
        }
        _ if hit.current => {}
        _ => {
            view.addr.clone_from(&hit.addr);
            commands.push(view.connections.connect(&hit.addr));
        }
    }
}

/// Returns true if it was clicked.
fn row(ui: &mut Ui, state: &State, view: &mut View, hit: &Hit, marked: bool, scroll: bool) -> bool {
    const LOGO: f32 = 30.0;
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = format!("{}, {}", hit.title, hit.detail);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, marked, &name));
    if marked && scroll {
        response.scroll_to_me(None);
    }
    row_background(ui, rect, marked, response.hovered());

    let visuals = ui.visuals().clone();
    let (text, weak) = (visuals.text_color(), visuals.weak_text_color());
    let image = Rect::from_center_size(
        pos2(rect.left() + 14.0 + LOGO / 2.0, rect.center().y),
        vec2(LOGO, LOGO),
    );
    let logo = match hit.target {
        // the logos of other ensembles are not known by SId alone
        Target::Service(sid) if hit.current => state.logo(sid),
        _ => None,
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(image));
    if !logo.is_some_and(|logo| view.textures.show(&mut child, logo, image.size())) {
        initial(ui, image, &hit.title);
    }

    let action = match (&hit.target, hit.current) {
        _ if !hit.reachable => "not found by the last scan",
        (Target::Service(_), _) => "Play",
        (_, true) => "Connected",
        _ => "Connect",
    };
    let font = FontId::proportional(11.5);
    let right = rect.right_center() - vec2(12.0, 0.0);
    let painter = ui.painter();
    let action = painter.text(right, Align2::RIGHT_CENTER, action, font.clone(), weak);
    let left = image.right() + 10.0;
    let clip = rect.with_min_x(left).with_max_x(action.left() - 8.0);
    let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
    let title = FontId::new(13.5, theme::semibold());
    let y = rect.center().y;
    painter.text(
        pos2(left, y - 1.0),
        Align2::LEFT_BOTTOM,
        &hit.title,
        title,
        text,
    );
    painter.text(
        pos2(left, y + 2.0),
        Align2::LEFT_TOP,
        &hit.detail,
        font,
        weak,
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use edinburgh_app_core::scan::{Endpoint, Found, FoundService};
    use edinburgh_app_core::testing::ensemble;

    fn found(port: u16, label: &str, services: &[(u32, &str)]) -> Found {
        Found {
            endpoint: Endpoint {
                host: "host".into(),
                port,
            },
            eid: port,
            label: label.into(),
            cus: 0,
            services: services
                .iter()
                .map(|(sid, label)| FoundService {
                    sid: *sid,
                    label: (*label).into(),
                    audio: true,
                })
                .collect(),
            reachable: true,
        }
    }

    /// Connected to host:1, which was also found by a scan.
    fn state() -> State {
        let mut state = State::default();
        state.link = Link::Connected;
        state.addr = "host:1".into();
        state.ensemble = Some(ensemble(0x4001, &[(0x4f01, 5)]));
        state.scan.found = vec![
            found(1, "Ensemble", &[(0x4f01, "Service 4F01")]),
            found(2, "Zürich", &[(0x4f02, "Rock Service"), (0x4f03, "Jazz")]),
            found(3, "Basel", &[(0x4f03, "Jazz"), (0x4f04, "Zürich FM")]),
        ];
        state
    }

    fn titles(query: &str) -> (Vec<String>, Vec<String>) {
        let (services, ensembles) = search(query, &state(), &Connections::default());
        let names = |hits: Vec<Hit>| {
            let names = hits.into_iter().map(|h| format!("{}@{}", h.title, h.addr));
            names.collect()
        };
        (names(services), names(ensembles))
    }

    #[test]
    fn finds_services_with_their_ensembles() {
        assert_eq!(titles("jazz").0, ["Jazz@host:3", "Jazz@host:2"]);
        assert_eq!(titles("jazz zürich").0, ["Jazz@host:2"]);
        assert_eq!(titles("0x4F04").0, ["Zürich FM@host:3"]);
        // listed once, although received and found, and before one with the word later
        assert_eq!(
            titles("serv").0,
            ["Service 4F01@host:1", "Rock Service@host:2"]
        );
        assert!(titles(" ").0.is_empty());
    }

    #[test]
    fn finds_ensembles_but_not_all_of_their_services() {
        let (services, ensembles) = titles("zürich");
        assert_eq!(services, ["Zürich FM@host:3"]);
        assert_eq!(ensembles, ["Zürich@host:2"]);
        assert_eq!(titles("ensemble").1, ["Ensemble@host:1"]);
    }

    #[test]
    fn offers_to_connect_to_an_address() {
        assert_eq!(titles("other:8855").1, ["other:8855@other:8855"]);
        // a known one is not offered twice
        assert_eq!(titles("host:2").1, ["Zürich@host:2"]);
    }

    #[test]
    fn plays_here_or_connects_first() {
        let state = state();
        let run = |query| {
            let mut view = View::default();
            let mut commands = Vec::new();
            let (services, ensembles) = search(query, &state, &view.connections);
            let hit = services.into_iter().chain(ensembles).next().unwrap();
            open(&hit, &state, &mut view, &mut commands);
            commands.pop()
        };
        assert!(matches!(run("4f01"), Some(Command::Play(id)) if id.scid == 5));
        assert!(
            matches!(run("rock"), Some(Command::Tune { addr, sid: Some(0x4f02) }) if addr == "host:2")
        );
        assert!(matches!(
            run("new:1"),
            Some(Command::Tune { sid: None, .. })
        ));
        assert!(run("ensemble").is_none());
    }
}
