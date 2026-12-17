//! What the ensemble signals besides its services: announcements, emergency warnings, and how
//! often everything is repeated.

use dablib::dab::fic_stats::{FicStats, FigStats};
use dablib::dab::{Announcement, Ensemble, EwsAlert, EwsPhase, EwsStage, LocationCode};
use edinburgh_app_core::announcements::{cluster, ignored, types};
use edinburgh_app_core::fic;
use edinburgh_app_core::model::State;
use egui::{Align, Layout, RichText, ScrollArea, Ui};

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
        card(ui, "Emergency warnings (EWS)", |ui| match &ensemble.ews {
            None => {
                ui.weak("The ensemble does not take part.");
            }
            Some(ews) if ews.alerts.is_empty() => {
                ui.label("The ensemble takes part. There is no alert.");
            }
            Some(ews) => {
                for (n, alert) in ews.alerts.iter().enumerate() {
                    if n > 0 {
                        ui.separator();
                    }
                    ui.push_id(n, |ui| warning(ui, state, alert));
                }
            }
        });
        card(ui, "Fast information channel (FIC)", |ui| {
            match &state.fic {
                None => {
                    ui.weak("nothing received yet");
                }
                Some(stats) => repetition(ui, state, stats),
            }
        });
    });
}

fn label(label: &Option<String>) -> &str {
    label.as_deref().unwrap_or("(no label)")
}

fn source(state: &State, scid: u8) -> String {
    let components = state.components();
    let carrying = components.iter().filter(|c| c.id.scid == scid);
    let carrying: Vec<_> = carrying.map(|c| c.label).collect();
    if carrying.is_empty() {
        return format!("sub-channel {scid}");
    }
    format!("{} (sub-channel {scid})", carrying.join(", "))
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
    let source = source(state, announcement.subchannel_id);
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

fn warning(ui: &mut Ui, state: &State, alert: &EwsAlert) {
    let test = alert.stage == Some(EwsStage::Test);
    let visuals = ui.visuals();
    let color = if test {
        visuals.weak_text_color()
    } else {
        visuals.error_fg_color
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(color, "■");
        let stage = alert.stage.map(|s| s.to_string());
        ui.label(strong(stage.as_deref().unwrap_or("Level not known")));
        let phase = match alert.phase {
            EwsPhase::PreTrigger => "about to start",
            EwsPhase::Trigger => "starting",
            EwsPhase::Sustain => "going on",
            EwsPhase::End => "ending",
        };
        badge(ui, phase.into());
        if test {
            badge(ui, "not a real alert".into());
        }
    });
    let carried = match (alert.ensemble_id, alert.subchannel_id) {
        (Some(eid), _) => format!("another ensemble, EId 0x{eid:04X}"),
        (None, Some(scid)) => source(state, scid),
        (None, None) => "not known".into(),
    };
    let mut rows = vec![("Carried by", carried)];
    if let Some(second) = alert.start_second {
        rows.push(("Starts", format!("at second {second} of the minute")));
    }
    if let Some(incident) = alert.incident {
        rows.push(("Incident", incident.to_string()));
    }
    match alert.area.as_deref() {
        None => rows.push(("Area", "not known".into())),
        Some([]) => rows.push(("Area", "entire coverage area".into())),
        Some(codes) => {
            let names: Vec<_> = codes.iter().map(LocationCode::to_string).collect();
            rows.push(("Area", names.join(", ")));
            rows.push(("Extent", extent(codes)));
        }
    }
    properties(ui, "alert", rows);
}

/// Of all codes together, in degrees.
fn extent(codes: &[LocationCode]) -> String {
    let bounds: Vec<_> = codes.iter().map(LocationCode::bounds).collect();
    let min = |values: &mut dyn Iterator<Item = f64>| values.fold(f64::INFINITY, f64::min);
    let max = |values: &mut dyn Iterator<Item = f64>| values.fold(f64::NEG_INFINITY, f64::max);
    format!(
        "latitude {:.2}° to {:.2}°, longitude {:.2}° to {:.2}°",
        min(&mut bounds.iter().map(|b| b.south)),
        max(&mut bounds.iter().map(|b| b.north)),
        min(&mut bounds.iter().map(|b| b.west)),
        max(&mut bounds.iter().map(|b| b.east)),
    )
}

/// Every FIG with its entry that is repeated the least.
fn repetition(ui: &mut Ui, state: &State, stats: &FicStats) {
    ui.horizontal_wrapped(|ui| {
        let used = fic::share(stats, stats.used);
        ui.label(strong(format!("{used:.1} % used")));
        let slow = stats.figs.iter().filter(|f| !fic::slow(f).is_empty());
        match slow.count() {
            0 => ui.weak("nothing is repeated too slowly"),
            n => ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("repeated too slowly: {n} of {} FIGs", stats.figs.len()),
            ),
        };
    });
    ui.weak(format!(
        "Last {} s. Intervals are those of the slowest entry, in ms.",
        (stats.duration_ms + 500) / 1000
    ));
    ui.add_space(4.0);
    egui::Grid::new("figs")
        .num_columns(8)
        .spacing([24.0, 6.0])
        .min_row_height(0.0)
        .show(ui, |ui| {
            for name in [
                "FIG", "Content", "Entries", "Interval", "Nominal", "Longest", "FIC %",
            ] {
                caption(ui, name);
            }
            ui.end_row();
            for fig in &stats.figs {
                let slow = fic::slow(fig);
                ui.label(format!("{}/{}", fig.kind, fig.ext));
                ui.label(fic::name(fig.kind, fig.ext));
                number(ui, fig.entries.len().to_string().into());
                let mut interval = RichText::new(ms(fig.interval_ms()));
                if !slow.is_empty() {
                    interval = interval.color(ui.visuals().warn_fg_color);
                }
                let interval = number(ui, interval);
                if !slow.is_empty() {
                    interval.on_hover_ui(|ui| slowest(ui, state, fig));
                }
                number(ui, ms(fig.nominal_ms).into());
                number(ui, ms(fig.longest_ms()).into());
                let share = fic::share(stats, fig.bytes);
                number(ui, format!("{share:.1}").into());
                // the last column takes the rest of the width
                ui.label("");
                ui.end_row();
            }
        });
}

fn ms(value: Option<u32>) -> String {
    value.map_or("–".into(), |ms| ms.to_string())
}

fn number(ui: &mut Ui, text: RichText) -> egui::Response {
    let layout = Layout::right_to_left(Align::Center);
    ui.with_layout(layout, |ui| ui.label(text)).inner
}

fn slowest(ui: &mut Ui, state: &State, fig: &FigStats) {
    const MAX: usize = 12;
    let slow = fic::slow(fig);
    let services = state.ensemble.iter().flat_map(|e| &e.services);
    let name = |id: u32| {
        if !fic::has_sid(fig) {
            return id.to_string();
        }
        let service = services.clone().find(|s| s.sid == id);
        let label = service.and_then(|s| s.label.as_deref()).unwrap_or_default();
        format!("0x{id:04X} {label}")
    };
    let text = format!("Too slow: {} of {} entries", slow.len(), fig.entries.len());
    ui.label(strong(text));
    for entry in slow.iter().take(MAX) {
        ui.label(format!("{} ms  {}", ms(entry.interval_ms), name(entry.id)));
    }
    if slow.len() > MAX {
        ui.weak(format!("and {} more", slow.len() - MAX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dablib::dab::fic_stats::FigEntryStats;
    use edinburgh_app_core::testing::{announcement, announcement_support, ensemble_with, ews};

    const SERVICES: [(u16, u8); 2] = [(0x4f01, 5), (0x4f02, 6)];

    fn texts(state: &State) -> String {
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let mut texts = String::new();
        // fonts are available from the second frame on
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 1200.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| show(ui, state));
            output.textures_delta.clear();
            texts.clear();
            for shape in &output.shapes {
                collect(&shape.shape, &mut texts);
            }
        }
        texts
    }

    fn alerts(figs: &[&[u8]]) -> String {
        let figs: Vec<_> = figs.iter().map(|f| ews(f)).collect();
        let mut state = State::default();
        state.ensemble = Some(ensemble_with(0x4001, &SERVICES, &figs));
        texts(&state)
    }

    #[test]
    fn tells_alerts_tests_and_participation_apart() {
        assert!(alerts(&[]).contains("does not take part"));
        assert!(alerts(&[&[0x8f]]).contains("There is no alert"));

        // trigger on sub-channel 5, level 1 start, incident 5, entire ensemble
        let alert = alerts(&[&[0x0f, 0x45, 0x85]]);
        assert!(alert.contains("Level 1 Start") && alert.contains("Service 4F01"));
        assert!(alert.contains("entire coverage area") && !alert.contains("not a real"));
        // of a part of Wales
        let alert = alerts(&[&[0x0f, 0x45, 0x85, 0x0a, 0x1b, 0x60]]);
        assert!(
            alert.contains("Z10:B6") && alert.contains("49.50° to 51.75°"),
            "{alert}"
        );
        let test = alerts(&[&[0x0f, 0x45, 0xf5]]);
        assert!(test.contains("not a real alert"), "{test}");
        // its start was missed
        let alert = alerts(&[&[0x8f, 0x85]]);
        assert!(alert.contains("Level not known") && alert.contains("not known"));
        assert!(!alert.contains("entire coverage area"));
    }

    #[test]
    fn lists_the_repetition_of_the_figs() {
        let mut state = State::default();
        state.ensemble = Some(ensemble_with(0x4001, &SERVICES, &[]));
        let entry = |id, interval| FigEntryStats {
            id,
            scids: None,
            interval_ms: Some(interval),
            longest_ms: Some(1700),
        };
        state.fic = Some(FicStats {
            duration_ms: 9984,
            capacity: 1000,
            used: 250,
            figs: vec![FigStats {
                kind: 1,
                ext: 1,
                count: 2,
                bytes: 44,
                nominal_ms: Some(1000),
                entries: vec![entry(0x4f01, 1000), entry(0x4f02, 1560)],
            }],
        });
        let texts = texts(&state);
        for text in [
            "25.0 % used",
            "1 of 1 FIGs",
            "Programme service label",
            "1560",
            "4.4",
        ] {
            assert!(texts.contains(text), "{text} is missing in:\n{texts}");
        }
    }

    #[test]
    fn shows_running_and_ignored_announcements() {
        let figs = [
            announcement_support(0x4f01, 2, &[3]),
            announcement(3, 2, 6),
            announcement(255, 1, 9),
        ];
        let mut state = State::default();
        state.ensemble = Some(ensemble_with(0x4001, &SERVICES, &figs));
        let texts = texts(&state);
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
