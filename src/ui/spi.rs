//! SPI carousel: service information, schedules and transmitted objects.

mod objects;
mod schedule;
mod services;

use std::sync::Arc;

use dablib::dab::spi::SpiCarouselStatus;
use egui::{Color32, Rect, Ui, UiBuilder, pos2, vec2};

use edinburgh_app_core::model::{ComponentId, State};
use edinburgh_app_core::spi::Key;

use super::View;
use super::widgets::{progress, segmented};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Services,
    Schedule,
    Objects,
}

#[derive(Default)]
pub struct SpiView {
    pub section: Section,
    /// The service shown. It can be one of another ensemble.
    pub service: Option<Key>,
    /// The selection of the service list that `service` was taken from.
    followed: Option<ComponentId>,
    /// The schedule was scrolled to the present for this service.
    scrolled: Option<Key>,
    /// TransportId
    pub object: Option<u16>,
    pub hex: bool,
    text: Option<Text>,
}

/// Content of an object, kept while it is shown.
struct Text {
    body: Arc<[u8]>,
    hex: bool,
    lines: Vec<String>,
}

impl SpiView {
    /// Show the service selected in the list of the ensemble, whenever that changes.
    fn follow(&mut self, state: &State, selected: Option<ComponentId>) {
        let ecc = state.ensemble.as_ref().and_then(|e| e.ecc);
        if let (Some(ecc), Some(id)) = (ecc, selected.filter(|_| selected != self.followed)) {
            self.service = Some((ecc, id.sid));
            self.followed = selected;
        }
    }
}

/// Select a service here, and in the list if it is part of the ensemble.
fn select(state: &State, view: &mut View, key: Key) {
    view.spi.service = Some(key);
    if let Some(id) = state.primary_audio(key.1) {
        view.selected = Some(id);
        view.spi.followed = Some(id);
    }
}

pub fn show(ui: &mut Ui, state: &State, view: &mut View) {
    let spi = &state.spi;
    let Some(status) = &spi.status else {
        ui.centered_and_justified(|ui| ui.weak("no SPI received"));
        return;
    };
    view.spi.follow(state, view.selected);

    let services = format!("Services ({})", spi.services().len());
    let objects = format!("Objects ({})", spi.objects.len());
    let sections = [
        (Section::Services, services.as_str()),
        (Section::Schedule, "Schedule"),
        (Section::Objects, objects.as_str()),
    ];
    segmented(ui, &mut view.spi.section, &sections);
    ui.add_space(2.0);
    carousel(ui, status);
    ui.add_space(4.0);
    match view.spi.section {
        Section::Services => services::show(ui, state, view),
        Section::Schedule => schedule::show(ui, state, view),
        Section::Objects => objects::show(ui, state, view),
    }
}

fn carousel(ui: &mut Ui, status: &SpiCarouselStatus) {
    ui.horizontal(|ui| {
        ui.weak(format!(
            "SubCh {}  •  address {}",
            status.scid, status.address
        ));
        progress(ui, status.received, status.objects);
        ui.weak(format!("{} / {} received", status.received, status.objects));
        if status.invalid > 0 {
            let color = ui.visuals().error_fg_color;
            ui.colored_label(color, format!("{} invalid", status.invalid));
        }
    });
}

/// A list and what is selected in it: side by side, or one above the other in a narrow window.
/// `share` is the part of the width for the list.
fn halves(ui: &Ui, share: f32) -> [Rect; 2] {
    const SIDE_BY_SIDE: f32 = 680.0;
    const GAP: f32 = 16.0;
    let area = ui.available_rect_before_wrap();
    let (mut first, mut second) = (area, area);
    if area.width() >= SIDE_BY_SIDE {
        let middle = (area.left() + area.width() * share).round();
        first.max.x = middle - GAP / 2.0;
        second.min.x = middle + GAP / 2.0;
    } else {
        let middle = (area.top() + area.height() * 0.45).round();
        first.max = pos2(area.right(), middle - GAP / 2.0);
        second.min = pos2(area.left(), middle + GAP / 2.0);
    }
    [first, second]
}

fn half(ui: &mut Ui, id: &str, rect: Rect, content: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(id), |ui| {
        ui.set_clip_rect(rect.expand(1.0).intersect(ui.clip_rect()));
        content(ui);
    });
}

/// Behind images, so that transparent parts and any color are visible.
fn checkerboard(ui: &Ui, rect: Rect) {
    const CELL: f32 = 8.0;
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 0, Color32::from_gray(150));
    let (columns, rows) = (rect.width() / CELL, rect.height() / CELL);
    for y in 0..rows.ceil() as usize {
        for x in (y % 2..columns.ceil() as usize).step_by(2) {
            let min = rect.min + vec2(x as f32, y as f32) * CELL;
            let cell = Rect::from_min_size(min, vec2(CELL, CELL));
            painter.rect_filled(cell, 0, Color32::from_gray(120));
        }
    }
}

fn message(ui: &mut Ui, text: &str) {
    ui.add_space(16.0);
    ui.vertical_centered(|ui| ui.weak(text));
}
