//! Programmes of a service by day.

use std::time::Duration;

use egui::{Align, Layout, RichText, ScrollArea, Ui, vec2};

use edinburgh_app_core::format::{duration, name, now, time_as, time_zone};
use edinburgh_app_core::model::State;
use edinburgh_app_core::spi::{Broadcast, Key};

use super::super::services::{LOGO_SIZE, entry};
use super::super::widgets::{caption, small, strong};
use super::super::{View, logo_of, theme};
use super::{half, halves, message, select};

pub fn show(ui: &mut Ui, state: &State, view: &mut View) {
    let spi = &state.spi;
    let services = spi.scheduled();
    if services.is_empty() {
        match spi.schedules() {
            Some(0) => message(ui, "the carousel has no programme information (PI)"),
            Some(n) => message(
                ui,
                &format!("none of {n} objects with programme information received yet"),
            ),
            None => message(ui, "no programme information received yet"),
        }
        return;
    }
    // the programme on air changes
    ui.ctx().request_repaint_after(Duration::from_secs(10));

    let mut services: Vec<_> = services
        .into_iter()
        .map(|key| (service_name(state, key), key))
        .collect();
    services.sort_by_cached_key(|(name, _)| name.to_lowercase());
    let [list, programmes] = halves(ui, 0.35);
    half(ui, "list", list, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (name, key) in &services {
                service(ui, state, view, name, *key);
            }
        });
    });
    half(ui, "programmes", programmes, |ui| {
        let selected = view.spi.service;
        match services.iter().find(|(_, key)| Some(*key) == selected) {
            Some((name, key)) => day_by_day(ui, state, view, name, *key),
            None => message(ui, "no schedule for the selected service"),
        }
    });
}

fn service_name(state: &State, key: Key) -> String {
    if let Some(service) = state.spi.service(key) {
        return name(&service.names).to_owned();
    }
    let id = state.primary_audio(key.1);
    let component = id.and_then(|id| state.component(id));
    component.map_or_else(|| format!("0x{:04X}", key.1), |c| c.label.to_owned())
}

fn service(ui: &mut Ui, state: &State, view: &mut View, name: &str, key: Key) {
    let schedule = state.spi.schedule(key);
    let time = now();
    let on_air = schedule.iter().find(|b| b.is_on_air(time));
    let title = on_air.map_or("", |b| title(b));
    ui.push_id(key, |ui| {
        ui.horizontal(|ui| {
            logo_of(ui, state, &mut view.textures, key.1, name, LOGO_SIZE);
            let selected = view.spi.service == Some(key);
            if entry(ui, name, title, selected).clicked() {
                select(state, view, key);
            }
        });
    });
}

fn title<'a>(broadcast: &Broadcast<'a>) -> &'a str {
    name(&broadcast.programme.names)
}

fn day_by_day(ui: &mut Ui, state: &State, view: &mut View, name: &str, key: Key) {
    let schedule = state.spi.schedule(key);
    let time = now();
    let mut scroll = view.spi.scrolled != Some(key);
    ui.horizontal(|ui| {
        ui.heading(name);
        let zones = schedule.first().map(|b| time_zone(&b.start));
        ui.weak(zones.unwrap_or_default());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let covered = schedule.iter().any(|b| b.end > time);
            scroll |= ui
                .add_enabled(covered, egui::Button::new("Now"))
                .on_disabled_hover_text("The schedule is in the past")
                .clicked();
        });
    });
    view.spi.scrolled = Some(key);

    // the one on air or the next one
    let current = schedule.iter().position(|b| b.end > time);
    ScrollArea::vertical()
        .id_salt(key)
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut day = String::new();
            for (n, broadcast) in schedule.iter().enumerate() {
                let this_day = time_as(&broadcast.start, "%A, %e %B %Y");
                if this_day != day {
                    ui.add_space(8.0);
                    caption(ui, &this_day);
                    day = this_day;
                }
                let rect = programme(ui, broadcast, broadcast.is_on_air(time));
                if scroll && Some(n) == current {
                    ui.scroll_to_rect(rect, Some(Align::Center));
                }
            }
        });
}

fn programme(ui: &mut Ui, broadcast: &Broadcast, on_air: bool) -> egui::Rect {
    let background = ui.painter().add(egui::Shape::Noop);
    let response = ui.horizontal_top(|ui| {
        ui.add_space(10.0);
        let mut start = RichText::new(time_as(&broadcast.start, "%H:%M")).monospace();
        if on_air {
            start = start.color(theme::live(ui.visuals()));
        }
        ui.label(start);
        ui.allocate_ui_with_layout(vec2(48.0, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_min_width(48.0);
            let length = broadcast.end - broadcast.start.utc;
            if length > 0 {
                small(ui, &minutes(length)).on_hover_text(format!("Duration {}", duration(length)));
            }
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(strong(title(broadcast)));
            let programme = broadcast.programme;
            let short = programme.short_description.as_ref();
            if let Some(text) = short.or(programme.long_description.as_ref()) {
                let text = ui.weak(text);
                if let Some(long) = &programme.long_description {
                    text.on_hover_text(long);
                }
            }
            if !programme.genres.is_empty() {
                small(ui, &format!("Genre {}", programme.genres.join("  ")));
            }
        });
    });
    let rect = response.response.rect.expand2(vec2(0.0, 2.0));
    let rect = rect.with_max_x(ui.max_rect().right());
    if on_air {
        // the height is only known now
        ui.painter().set(
            background,
            egui::Shape::rect_filled(rect, theme::RADIUS, ui.visuals().extreme_bg_color),
        );
    }
    ui.add_space(2.0);
    rect
}

fn minutes(seconds: i64) -> String {
    format!("{} min", seconds / 60)
}
