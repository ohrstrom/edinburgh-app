//! The running version in the status line, and the update to a newer one.

use egui::{
    Align, Button, FontId, Frame, Layout, Popup, PopupCloseBehavior, ProgressBar, RichText, Ui,
};

use edinburgh_app_core::format::clock;
use edinburgh_app_core::recorder::Recording;
use edinburgh_app_core::update::{Activity, RELEASES, Request, Status, VERSION};

use super::theme;
use super::widgets::{primary_button, small, strong};

#[derive(Default)]
pub struct UpdateView {
    pub status: Status,
    /// Check at start and once a day.
    pub automatic: bool,
    /// Made in this frame.
    pub request: Option<Request>,
}

/// The version. It becomes an offer if there is a newer one.
pub fn version(ui: &mut Ui, recording: &Recording, view: &mut UpdateView) {
    let visuals = ui.visuals().clone();
    let (text, color) = match (&view.status.activity, &view.status.available) {
        (Activity::Downloading(_) | Activity::Installing | Activity::Installed, _) => {
            ("Updating…".into(), visuals.hyperlink_color)
        }
        (_, Some(release)) => (
            format!("Update to {}", release.version),
            visuals.hyperlink_color,
        ),
        _ => (VERSION.to_owned(), visuals.weak_text_color()),
    };
    let text = RichText::new(text).font(FontId::proportional(11.5));
    let button = ui
        .add(Button::new(text.color(color)).frame(false))
        .on_hover_text("Version and updates");
    let frame = Frame::popup(ui.style())
        .inner_margin(12)
        .stroke((1.0, theme::outline(&visuals)));
    Popup::menu(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(6.0)
        // normal buttons, not those of a menu
        .style(egui::style::StyleModifier::default())
        .layout(Layout::top_down(Align::Min))
        .frame(frame)
        .show(|ui| {
            ui.set_width(280.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            details(ui, recording, view);
        });
}

fn details(ui: &mut Ui, recording: &Recording, view: &mut UpdateView) {
    let status = &view.status;
    ui.label(strong(format!("EDInburgh {VERSION}")));
    let idle = matches!(status.activity, Activity::Idle);
    match (status.activity, &status.available) {
        (Activity::Checking, _) => {
            small(ui, "Checking for updates…");
        }
        (Activity::Downloading(ratio), _) => {
            small(ui, "Downloading…");
            let bar = ProgressBar::new(ratio).desired_height(6.0);
            ui.add(bar.fill(theme::mark(ui.visuals())));
        }
        (Activity::Installing | Activity::Installed, _) => {
            small(ui, "Installing, then restarting…");
        }
        (Activity::Idle, Some(release)) => {
            ui.label(format!("Version {} is available.", release.version));
            if status.installable {
                if recording.bytes() > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "The restart deletes the recordings.",
                    );
                }
                if primary_button(ui, "Update and restart", true).clicked() {
                    view.request = Some(Request::Install);
                }
            } else if primary_button(ui, "Open the download page", true).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&release.page));
            }
        }
        (Activity::Idle, None) => {
            let text = match status.checked {
                Some(time) => format!("Up to date, checked {}", clock(time)),
                None => "Not checked for updates yet".into(),
            };
            small(ui, &text);
        }
    }
    if let Some(error) = &status.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(idle, Button::new("Check now"))
            .on_hover_text("Asks GitHub for the releases")
            .clicked()
        {
            view.request = Some(Request::Check);
        }
        let page = status.available.as_ref().map_or(RELEASES, |r| &r.page);
        ui.hyperlink_to("Release notes", page);
    });
    if ui
        .checkbox(&mut view.automatic, "Check at start and once a day")
        .changed()
    {
        view.request = Some(Request::Automatic(view.automatic));
    }
}
