//! Top bar with navigation, search and connection, and the status line at the bottom.

use egui::{
    Align, Button, Color32, FontId, Frame, Key, Label, Layout, Popup, PopupCloseBehavior, Rect,
    Response, RichText, Sense, TextEdit, ThemePreference, Ui, ViewportCommand, vec2,
};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::format::{is_address, size_fixed};
use edinburgh_app_core::model::{Link, State, Stats};
use edinburgh_app_core::recorder::Recording;
use edinburgh_app_core::timing::Timing;

use super::icons::{self, Icon};
use super::widgets::{caption, icon_button, primary_button, segmented, small, strong};
use super::{Page, View, connections, search, theme, update};

const HEIGHT: f32 = 52.0;
const CONTROL: f32 = 32.0;
/// Room for the window buttons of macOS, which are on top of the bar.
const WINDOW_BUTTONS: f32 = 92.0;
/// The name is left out in narrower windows.
const WITH_NAME: f32 = 1000.0;

pub fn show(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    let bar = Rect::from_min_size(ui.max_rect().min, vec2(ui.available_width(), HEIGHT));
    if cfg!(target_os = "macos") {
        title_bar(ui, bar);
    }
    ui.spacing_mut().interact_size.y = CONTROL;
    let size = vec2(ui.available_width(), HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(HEIGHT);
        let fullscreen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        if cfg!(target_os = "macos") && !fullscreen {
            ui.add_space(WINDOW_BUTTONS - 12.0);
        }
        if bar.width() >= WITH_NAME {
            name(ui);
            ui.add_space(12.0);
        }
        let pages = [
            (Page::Receiver, "Receiver"),
            (Page::Directory, "Directory"),
            (Page::Recorder, "Recorder"),
            (Page::Log, "Log"),
        ];
        let cells = segmented(ui, &mut view.page, &pages);
        if recording.settings.enabled {
            // seen from every page
            let color = ui.visuals().error_fg_color;
            let place = cells[2].right_center() - vec2(8.0, 0.0);
            ui.painter().circle_filled(place, 3.0, color);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme_button(ui);
            connection(ui, state, view, commands);
            let rest = ui.available_rect_before_wrap().shrink2(vec2(12.0, 0.0));
            let width = rest.width().min(480.0);
            if width > 100.0 {
                let field = Rect::from_center_size(rest.center(), vec2(width, CONTROL));
                search::show(ui, field, state, view, commands);
            }
        });
    });
}

/// The window has no title bar of its own: this one moves it.
fn title_bar(ui: &Ui, bar: Rect) {
    // below the controls, as these are added later
    let response = ui.interact(
        bar,
        ui.scope_id().with("title bar"),
        Sense::click_and_drag(),
    );
    if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if response.double_clicked() {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

fn name(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 0.0;
    let font = FontId::new(19.0, theme::bold());
    let part = |text: &str| RichText::new(text).font(font.clone());
    let brand = ui.visuals().hyperlink_color;
    for text in [
        part("EDI").color(brand),
        part("nburgh").color(ui.visuals().text_color()),
    ] {
        ui.add(egui::Label::new(text).selectable(false));
    }
    ui.spacing_mut().item_spacing.x = 8.0;
}

/// A click switches to the next preference.
fn theme_button(ui: &mut Ui) {
    let current = ui.ctx().options(|o| o.theme_preference);
    let (icon, name, next) = match current {
        ThemePreference::System => (
            Icon::Display,
            "Theme: as the system",
            ThemePreference::Light,
        ),
        ThemePreference::Light => (Icon::Sun, "Theme: light", ThemePreference::Dark),
        ThemePreference::Dark => (Icon::Moon, "Theme: dark", ThemePreference::System),
    };
    if icon_button(ui, icon, name, vec2(CONTROL, CONTROL), None).clicked() {
        ui.ctx().set_theme(next);
    }
}

/// The state of the connection. A click opens the address and the connections used before.
fn connection(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    const MARGIN: f32 = 24.0;
    let visuals = ui.visuals().clone();
    let label = state.ensemble.as_ref().and_then(|e| e.label.clone());
    let (color, text) = match state.link {
        Link::Disconnected if state.error.is_some() => {
            (visuals.error_fg_color, "Disconnected".to_owned())
        }
        Link::Disconnected => (visuals.weak_text_color(), "Not connected".to_owned()),
        Link::Connecting => (visuals.warn_fg_color, "Connecting…".to_owned()),
        Link::Connected => (theme::live(&visuals), label.unwrap_or(state.addr.clone())),
    };
    let width = if ui.ctx().content_rect().width() < 1000.0 {
        150.0
    } else {
        200.0
    };
    let button = Button::new(text.trim())
        .truncate()
        .min_size(vec2(width, CONTROL));
    let button = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding.x = MARGIN;
            ui.set_max_width(width);
            ui.add(button)
        })
        .inner;
    let rect = button.rect;
    let painter = ui.painter();
    painter.circle_filled(rect.left_center() + vec2(12.0, 0.0), 3.5, color);
    let arrow = Rect::from_center_size(rect.right_center() - vec2(13.0, 0.0), vec2(10.0, 10.0));
    icons::paint(painter, arrow, Icon::Down, 9.0, visuals.weak_text_color());

    let frame = Frame::popup(ui.style())
        .inner_margin(12)
        .stroke((1.0, theme::outline(&visuals)));
    Popup::menu(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(4.0)
        .frame(frame)
        .show(|ui| {
            ui.set_width(320.0);
            address(ui, state, view, commands);
            connections::menu(ui, state, view, commands);
        });
}

fn address(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    if state.link != Link::Disconnected {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(strong(&state.addr)).truncate());
        });
        if ui.button("Disconnect").clicked() {
            commands.push(Command::Disconnect);
        }
        return;
    }
    caption(ui, "Address");
    ui.horizontal(|ui| {
        let input = TextEdit::singleline(&mut view.addr)
            .hint_text("host:port")
            .margin(vec2(8.0, 6.0))
            .desired_width(210.0);
        let input = ui.add(input);
        let submitted = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let valid = is_address(view.addr.trim());
        let clicked = primary_button(ui, "Connect", valid).clicked();
        if valid && (submitted || clicked) {
            commands.push(view.connections.connect(view.addr.trim()));
            view.page = Page::Receiver;
            ui.close();
        }
    });
}

/// Facts about the ensemble and the connection.
pub fn status(ui: &mut Ui, state: &State, recording: &Recording, view: &mut View) {
    ui.add_space(3.0);
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    // the right side first: the left one gets what remains
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        update::version(ui, recording, &mut view.update);
        if state.link == Link::Connected {
            ui.add_space(6.0);
            reception(ui, &state.stats);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let text = RichText::new(ensemble(state)).font(FontId::proportional(11.5));
            ui.add(Label::new(text.weak()).selectable(false).truncate());
        });
    });
    ui.add_space(3.0);
}

fn ensemble(state: &State) -> String {
    let mut facts = Vec::new();
    if let Some(ensemble) = &state.ensemble {
        facts.extend(ensemble.label.as_ref().map(|l| l.trim().to_owned()));
        facts.extend(ensemble.eid.map(|eid| format!("EId 0x{eid:04X}")));
        facts.extend(ensemble.ecc.map(|ecc| format!("ECC {ecc:02X}")));
        facts.push(format!("{} services", ensemble.services.len()));
    }
    if let Some(spi) = &state.spi.status {
        facts.push(format!("SPI {}/{}", spi.received, spi.objects));
    }
    if facts.is_empty() {
        facts.push("no ensemble".into());
    }
    facts.join("  ·  ")
}

/// From right to left.
fn reception(ui: &mut Ui, stats: &Stats) {
    ui.spacing_mut().item_spacing.x = 14.0;
    slot(ui, "000.00 MB", &size_fixed(stats.bytes));
    slot(ui, "00000 frames", &format!("{} frames", stats.frames));
    slot(ui, "0000 kbit/s", &format!("{:.0} kbit/s", stats.kbps));
    let details = format!(
        "{} of {} FIBs discarded because of a CRC error",
        stats.fib_errors, stats.fibs
    );
    errors(ui, stats.fib_errors, "FIB", details);
    let details = format!(
        "{} of {} EDI packets dropped because of a CRC error. Their FIBs are not counted.",
        stats.dropped,
        stats.frames + stats.dropped
    );
    errors(ui, stats.dropped, "EDI", details);
    let (text, details) = margin(stats.margins.timing());
    slot(ui, "margin +0000 ms", &text).on_hover_text(details);
}

/// Text with a fixed place: as wide as the template, or wider if it has to be.
fn slot(ui: &mut Ui, template: &str, text: &str) -> Response {
    let width = |text: &str| {
        let font = FontId::proportional(11.5);
        let galley = ui
            .painter()
            .layout_no_wrap(text.into(), font, Color32::WHITE);
        galley.size().x
    };
    let size = vec2(width(template).max(width(text)), ui.available_height());
    let layout = Layout::right_to_left(Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_width(size.x);
        small(ui, text)
    })
    .inner
}

/// How early the frames arrive, and an explanation.
fn margin(timing: Timing) -> (String, String) {
    let ms = |ms: i64| match ms.abs() {
        0..10_000 => format!("{ms:+} ms"),
        _ => format!("{:+.1} s", ms as f64 / 1000.0),
    };
    match timing {
        Timing::Unknown => (
            "margin –".into(),
            "The margin of the EDI frames is measured from 5 s after connecting on.".into(),
        ),
        Timing::Missing => (
            "no timestamps".into(),
            "The EDI frames have no timestamps, so their margin is not known.".into(),
        ),
        Timing::Relative => (
            "relative time".into(),
            "The EDI frames only have relative timestamps, so their margin is not known.".into(),
        ),
        Timing::Margin(margin) => (
            format!("margin {}", ms(margin.lowest)),
            format!(
                "Time from the arrival of the EDI frames to their transmission, negative if they \
                 are late.\nLast 5 s: {} to {}, lowest since connecting: {}\nOnly as accurate as \
                 the clock of this computer.",
                ms(margin.lowest),
                ms(margin.highest),
                ms(margin.worst)
            ),
        ),
    }
}

/// Number of errors, red if there are any.
fn errors(ui: &mut Ui, count: u64, kind: &str, details: String) {
    let plural = if count == 1 { "" } else { "s" };
    ui.scope(|ui| {
        if count > 0 {
            ui.visuals_mut().weak_text_color = Some(ui.visuals().error_fg_color);
        }
        let text = format!("{count} {kind} error{plural}");
        slot(ui, &format!("00 {kind} errors"), &text).on_hover_text(details);
    });
}
