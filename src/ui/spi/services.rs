//! Services as described by the service information.

use std::collections::BTreeSet;

use dablib::dab::spi::model::{Bearer, Multimedia, MultimediaKind, SiService};
use egui::{Image, Layout, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

use edinburgh_app_core::format::{is_web_url, name, time};
use edinburgh_app_core::model::State;
use edinburgh_app_core::spi::{Key, Spi, declared_size, service_key};

use super::super::services::{LOGO_SIZE, entry};
use super::super::widgets::{caption, card, small};
use super::super::{View, logo_of, properties, theme};
use super::{Section, checkerboard, half, halves, message, select};

pub fn show(ui: &mut Ui, state: &State, view: &mut View) {
    if state.spi.service_information.is_empty() {
        message(ui, "no service information received yet");
        return;
    }
    let [list, detail] = halves(ui, 0.4);
    half(ui, "list", list, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            documents(ui, &state.spi);
            ui.add_space(4.0);
            rows(ui, state, view);
            not_described(ui, state);
        });
    });
    half(ui, "detail", detail, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let key = view.spi.service;
            match key.and_then(|key| state.spi.service(key)) {
                Some(service) => service_detail(ui, state, view, service),
                None if key.is_some() => {
                    message(ui, "the selected service is not described by the SPI");
                }
                None => message(ui, "no service selected"),
            }
        });
    });
}

/// Where the information is from.
fn documents(ui: &mut Ui, spi: &Spi) {
    for (scope, si) in &spi.service_information {
        let info = &si.info;
        let mut facts = Vec::new();
        if let Some(ensemble) = &info.ensemble {
            facts.push(name(&ensemble.names).to_owned());
        }
        facts.push(scope.clone());
        let provider = info.service_provider.as_ref().or(info.originator.as_ref());
        facts.extend(provider.cloned());
        facts.extend(info.version.map(|v| format!("version {v}")));
        if info.creation_time.is_some() {
            facts.push(format!("created {}", time(info.creation_time.as_ref())));
        }
        facts.retain(|f| !f.is_empty());
        small(ui, &facts.join("  ·  "));
    }
}

fn rows(ui: &mut Ui, state: &State, view: &mut View) {
    let spi = &state.spi;
    let eid = state.ensemble.as_ref().and_then(|e| e.eid);
    for (n, service) in spi.services().into_iter().enumerate() {
        let key = service_key(service, eid);
        let title = name(&service.names);
        let mut facts = Vec::new();
        facts.extend(key.map(|(_, sid)| format!("0x{sid:04X}")));
        let logos = service.multimedia.len();
        if logos > 0 {
            let received = service.multimedia.iter().filter(|m| is_received(spi, m));
            facts.push(format!("{} / {logos} logos", received.count()));
        }
        facts.push(count(service.bearers.len(), "bearer"));
        let programmes = key.map_or(0, |key| spi.schedule(key).len());
        if programmes > 0 {
            facts.push(count(programmes, "programme"));
        }

        ui.push_id(n, |ui| {
            ui.horizontal(|ui| {
                let sid = key.map_or(0, |(_, sid)| sid);
                logo_of(ui, state, &mut view.textures, sid, title, LOGO_SIZE);
                let selected = view.spi.service.is_some_and(|s| Some(s) == key);
                let response = entry(ui, title, &facts.join("  •  "), selected);
                if let Some(key) = key.filter(|_| response.clicked()) {
                    select(state, view, key);
                }
            });
        });
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn is_received(spi: &Spi, multimedia: &Multimedia) -> bool {
    let object = multimedia.url.as_ref().and_then(|url| spi.object(url));
    object.is_some_and(|(_, o)| o.body.is_some())
}

/// Audio services of the ensemble that the service information lacks.
fn not_described(ui: &mut Ui, state: &State) {
    let Some(ecc) = state.ensemble.as_ref().and_then(|e| e.ecc) else {
        return;
    };
    let components = state.components();
    let missing: BTreeSet<_> = components
        .iter()
        .filter(|c| c.is_audio() && state.spi.service((ecc, c.id.sid)).is_none())
        .map(|c| format!("{} (0x{:04X})", c.label, c.id.sid))
        .collect();
    if missing.is_empty() {
        return;
    }
    ui.add_space(10.0);
    let title = format!("In the ensemble, but not described ({})", missing.len());
    caption(ui, &title);
    for service in missing {
        ui.weak(service);
    }
}

fn service_detail(ui: &mut Ui, state: &State, view: &mut View, service: &SiService) {
    let eid = state.ensemble.as_ref().and_then(|e| e.eid);
    let key = service_key(service, eid);
    ui.heading(name(&service.names));
    card(ui, "Description", |ui| description(ui, state, service, key));
    if !service.multimedia.is_empty() {
        let title = format!("Logos ({})", service.multimedia.len());
        card(ui, &title, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (n, multimedia) in service.multimedia.iter().enumerate() {
                    ui.push_id(n, |ui| logo(ui, &state.spi, view, multimedia));
                }
            });
        });
    }
    let title = format!("Bearers ({})", service.bearers.len());
    card(ui, &title, |ui| bearers(ui, state, service, eid));
}

fn description(ui: &mut Ui, state: &State, service: &SiService, key: Option<Key>) {
    let names = &service.names;
    let mut rows = vec![
        ("Short name", names.short_name.clone()),
        ("Medium name", names.medium_name.clone()),
        ("Long name", names.long_name.clone()),
        (
            "Genres",
            Some(service.genres.join("  ")).filter(|g| !g.is_empty()),
        ),
    ];
    if let Some(radiodns) = &service.radiodns {
        rows.push(("RadioDNS", radiodns.fqdn.clone()));
        rows.push(("Identifier", radiodns.service_identifier.clone()));
    }
    let rows = rows.into_iter().filter_map(|(n, value)| Some((n, value?)));
    properties(ui, "names", rows);

    // receivers show one or the other
    let component = key.and_then(|(_, sid)| state.primary_audio(sid));
    if let Some(component) = component.and_then(|id| state.component(id)) {
        let label = component.label.trim();
        if names.medium_name.as_deref().is_some_and(|n| n != label) {
            let color = ui.visuals().warn_fg_color;
            ui.colored_label(color, format!("The label in the ensemble is “{label}”"));
        }
    }
    let descriptions = [&service.short_description, &service.long_description];
    for text in descriptions.into_iter().flatten() {
        ui.add_space(4.0);
        ui.label(text);
    }
    for link in &service.links {
        let Some(uri) = &link.uri else { continue };
        let text = link.description.as_ref().unwrap_or(uri);
        if is_web_url(uri) {
            ui.hyperlink_to(text, uri);
        } else {
            ui.label(uri);
        }
    }
}

/// An image with what was announced. Click: show the object.
fn logo(ui: &mut Ui, spi: &Spi, view: &mut View, multimedia: &Multimedia) {
    const SIZE: egui::Vec2 = vec2(128.0, 96.0);
    let url = multimedia.url.as_deref().unwrap_or_default();
    let object = spi.object(url);
    let kind = match multimedia.kind {
        Some(MultimediaKind::LogoUnrestricted) => "unrestricted",
        Some(MultimediaKind::LogoColourSquare) => "colour square",
        Some(MultimediaKind::LogoColourRectangle) => "colour rectangle",
        Some(MultimediaKind::Unknown) | None => "unknown kind",
    };
    let declared = declared_size(multimedia);
    let layout = Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(vec2(SIZE.x, SIZE.y + 50.0), layout, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, kind));
        let visuals = ui.visuals().clone();
        let painter = ui.painter();
        painter.rect_filled(rect, theme::RADIUS, visuals.extreme_bg_color);

        let mut problem = None;
        let mut image_size = None;
        match object {
            Some((_, object)) if object.is_image() => {
                let key = object.texture_key();
                let texture = view
                    .textures
                    .get_or_decode(ui.ctx(), &key, || object.pixels());
                if let Some(texture) = texture {
                    let original = texture.resolution_vec2();
                    image_size = Some((original.x as u32, original.y as u32));
                    let scale = (SIZE / original).min_elem().min(1.0);
                    let fitted = egui::Rect::from_center_size(rect.center(), original * scale);
                    checkerboard(ui, fitted);
                    Image::new(texture).paint_at(ui, fitted);
                }
            }
            Some((_, object)) if object.body.is_some() => problem = Some("not an image"),
            Some(_) => {}
            // an address on the web is not expected here
            None if is_web_url(url) => {}
            None if spi.complete_list => problem = Some("not in the carousel"),
            None => {}
        }
        if image_size.is_none() {
            let (text, color) = match problem {
                Some(problem) => (problem, visuals.error_fg_color),
                None => ("not received", visuals.weak_text_color()),
            };
            let font = egui::FontId::proportional(11.5);
            let center = egui::Align2::CENTER_CENTER;
            ui.painter().text(rect.center(), center, text, font, color);
        }
        if response.hovered() || response.has_focus() {
            let stroke = Stroke::new(1.0, visuals.hyperlink_color);
            ui.painter()
                .rect_stroke(rect, theme::RADIUS, stroke, StrokeKind::Inside);
        }
        if let Some((id, _)) = object.filter(|_| response.on_hover_text(url).clicked()) {
            view.spi.object = Some(id);
            view.spi.section = Section::Objects;
        }

        small(ui, kind);
        let size = |(width, height)| format!("{width}x{height}");
        match (declared, image_size) {
            (Some(declared), Some(real)) if declared != real => {
                let text = format!("{}, not {}", size(real), size(declared));
                let text = RichText::new(text).small().color(visuals.warn_fg_color);
                ui.label(text)
                    .on_hover_text("The image has another size than announced");
            }
            (_, Some(size_shown)) | (Some(size_shown), _) => {
                small(ui, &size(size_shown));
            }
            _ => {}
        }
    });
}

fn bearers(ui: &mut Ui, state: &State, service: &SiService, current: Option<u16>) {
    egui::Grid::new("bearers").num_columns(2).show(ui, |ui| {
        for bearer in &service.bearers {
            let text = RichText::new(bearer.to_string()).monospace();
            let eid = match bearer {
                Bearer::Dab { eid, .. } => Some(*eid),
                _ => None,
            };
            if eid.is_some() && eid == current {
                ui.label(text.color(theme::live(ui.visuals())));
                ui.weak("this ensemble");
            } else {
                ui.label(text);
                // if the directory knows it
                let found = state.scan.found.iter().find(|f| Some(f.eid) == eid);
                ui.weak(found.map_or("", |f| f.label.as_str()));
            }
            ui.end_row();
        }
    });
}
