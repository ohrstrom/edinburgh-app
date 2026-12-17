//! What the ensemble signals besides its services: announcements.

use dablib::dab::{Announcement, Ensemble};
use edinburgh_app_core::announcements::{cluster, ignored, types};
use edinburgh_app_core::model::State;
use egui::{ScrollArea, Ui};

use super::widgets::{badge, caption, card, strong};
use super::{properties, theme};

pub fn show(ui: &mut Ui, state: &State) {
    let Some(ensemble) = &state.ensemble else {
        ui.centered_and_justified(|ui| ui.weak("Connect to see what an ensemble signals."));
        return;
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        card(ui, "Announcements now", |ui| {
            if ensemble.announcements.is_empty() {
                ui.weak("none");
            }
            for (n, announcement) in ensemble.announcements.iter().enumerate() {
                if n > 0 {
                    ui.separator();
                }
                ui.push_id(n, |ui| running(ui, state, ensemble, announcement));
            }
        });
        card(ui, "Announcement support", |ui| support(ui, ensemble));
    });
}

fn label(label: &Option<String>) -> &str {
    label.as_deref().unwrap_or("(no label)")
}

fn running(ui: &mut Ui, state: &State, ensemble: &Ensemble, announcement: &Announcement) {
    let ignored = ignored(ensemble, announcement);
    let visuals = ui.visuals();
    let color = match ignored {
        Some(_) => visuals.error_fg_color,
        None => theme::live(visuals),
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(color, "■");
        ui.label(strong(types(&announcement.types)));
        badge(ui, format!("Cluster {}", cluster(announcement.cluster)));
    });
    let scid = announcement.subchannel_id;
    let carrying: Vec<_> = state
        .components()
        .iter()
        .filter(|c| c.id.scid == scid)
        .map(|c| c.label.to_owned())
        .collect();
    let mut source = format!("sub-channel {scid}");
    if !carrying.is_empty() {
        source = format!("{} ({source})", carrying.join(", "));
    }
    let interrupted: Vec<_> = ensemble
        .interrupted_services(announcement)
        .into_iter()
        .map(|s| label(&s.label))
        .collect();
    let effect = match ignored {
        Some(reason) => ("Ignored", reason.to_owned()),
        None => ("Interrupts", interrupted.join(", ")),
    };
    properties(ui, "announcement", [("Carried by", source), effect]);
}

fn support(ui: &mut Ui, ensemble: &Ensemble) {
    let alarms = match ensemble.al_flag {
        Some(true) => "allowed, they interrupt all services",
        Some(false) => "not allowed",
        None => "not known yet",
    };
    properties(ui, "alarms", [("Alarms", alarms)]);
    ui.add_space(4.0);

    let mut services: Vec<_> = ensemble
        .services
        .iter()
        .filter_map(|s| Some((s, s.announcement_support.as_ref()?)))
        .collect();
    if services.is_empty() {
        ui.weak("No service signals support for other announcements.");
        return;
    }
    services.sort_by_cached_key(|(s, _)| (label(&s.label).to_lowercase(), s.sid));
    egui::Grid::new("support")
        .num_columns(4)
        .spacing([24.0, 6.0])
        .min_row_height(0.0)
        .show(ui, |ui| {
            for name in ["Service", "SId", "Clusters", "Types"] {
                caption(ui, name);
            }
            ui.end_row();
            for (service, support) in services {
                let clusters: Vec<_> = support.clusters.iter().map(|c| cluster(*c)).collect();
                ui.label(label(&service.label));
                ui.label(format!("0x{:04X}", service.sid));
                ui.label(clusters.join(", "));
                ui.label(types(&support.types));
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use edinburgh_app_core::testing::{announcement, announcement_support, ensemble_with};

    #[test]
    fn shows_running_and_ignored_announcements() {
        let figs = [
            announcement_support(0x4f01, 2, &[3]),
            announcement(3, 2, 6),
            announcement(255, 1, 9),
        ];
        let mut state = State::default();
        let services = [(0x4f01, 5), (0x4f02, 6)];
        state.ensemble = Some(ensemble_with(0x4001, &services, &figs));
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let mut texts = String::new();
        // fonts are available from the second frame on
        for _ in 0..2 {
            let mut output = ctx.run_ui(Default::default(), |ui| show(ui, &state));
            output.textures_delta.clear();
            texts.clear();
            for shape in &output.shapes {
                collect(&shape.shape, &mut texts);
            }
        }
        for text in [
            "Road Traffic flash",
            "Service 4F02 (sub-channel 6)",
            "Interrupts",
            "(Al flag)",
            "0x4F01",
        ] {
            assert!(texts.contains(text), "{text} is missing in:\n{texts}");
        }
    }

    fn collect(shape: &egui::Shape, texts: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                texts.push_str(text.galley.text());
                texts.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts)),
            _ => {}
        }
    }
}
