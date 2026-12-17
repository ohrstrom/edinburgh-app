//! The ensemble: use of its capacity, and all services as tiles or as a table.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Color32, FontId, Label, Layout, Painter, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use dablib::dab::Subchannel;
use edinburgh_app_core::backend::Command;
use edinburgh_app_core::capacity::{Occupancy, TOTAL, occupancy};
use edinburgh_app_core::model::{Component, Link, State};
use edinburgh_app_core::pad;
use edinburgh_app_core::recorder::Recording;

use super::widgets::{card, segmented, strong};
use super::{View, logo, table, theme};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Services {
    #[default]
    Tiles,
    Table,
}

const BAR_HEIGHT: f32 = 44.0;
const TILE: egui::Vec2 = vec2(270.0, 96.0);
const SPACING: f32 = 8.0;

/// `embedded`: inside of a card that scrolls itself. An ensemble that is not connected has no
/// levels and nothing from the PAD.
pub fn show(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    view: &mut View,
    commands: &mut Vec<Command>,
    embedded: bool,
) {
    let Some(ensemble) = &state.ensemble else {
        ui.centered_and_justified(|ui| ui.weak("Connect to see the services of an ensemble."));
        return;
    };
    let components = state.components();
    let subchannels = &ensemble.subchannels;
    let mut bar = |ui: &mut Ui| capacity(ui, state, subchannels, &components, view, commands);
    if embedded {
        bar(ui);
    } else {
        card(ui, "Capacity (CU)", bar);
    }
    ui.add_space(8.0);
    let options = [(Services::Tiles, "Tiles"), (Services::Table, "Table")];
    segmented(ui, &mut view.services, &options);
    ui.add_space(4.0);
    match view.services {
        Services::Tiles => {
            ScrollArea::new([false, !embedded])
                .auto_shrink([false, embedded])
                .show(ui, |ui| {
                    tiles(ui, state, recording, &components, view, commands);
                });
        }
        Services::Table => table::show(ui, state, view, commands, !embedded),
    }
}

fn capacity(
    ui: &mut Ui,
    state: &State,
    subchannels: &[Subchannel],
    components: &[Component],
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    let placed = subchannels.iter().filter_map(|s| Some((s.start?, s.size?)));
    let occupancy = occupancy(placed);
    summary(ui, subchannels, &occupancy);

    let size = vec2(ui.available_width(), BAR_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter()
        .rect_filled(rect, theme::RADIUS, visuals.extreme_bg_color);
    let x = |cu: usize| rect.left() + cu.min(TOTAL) as f32 / TOTAL as f32 * rect.width();

    for subchannel in subchannels {
        let (Some(start), Some(size)) = (subchannel.start, subchannel.size) else {
            continue;
        };
        // a line between neighbours
        let right = (x(start + size) - 1.0).max(x(start) + 1.0);
        let block = Rect::from_x_y_ranges(x(start)..=right, rect.y_range());
        let response = ui.interact(
            block,
            ui.scope_id().with(("subchannel", subchannel.id)),
            Sense::click(),
        );
        let carried: Vec<_> = components
            .iter()
            .filter(|c| c.id.scid == subchannel.id)
            .collect();
        show_block(ui, state, view, block, &response, &carried);
        let name = carried.first().map_or("not used by a service", |c| c.label);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        if let Some(component) = carried.first() {
            if response.clicked() {
                view.selected = Some(component.id);
            }
            if response.double_clicked() && component.is_audio() {
                commands.push(Command::Play(component.id));
            }
        }
        response.on_hover_ui_at_pointer(|ui| describe(ui, subchannel, &carried));
    }
    let painter = ui.painter_at(rect);
    for (start, size) in &occupancy.conflicts {
        let conflict = Rect::from_x_y_ranges(
            x(*start)..=x(start + size).max(x(*start) + 2.0),
            rect.y_range(),
        );
        painter.rect_filled(conflict, 0.0, visuals.error_fg_color);
    }
    scale(ui);
}

fn summary(ui: &mut Ui, subchannels: &[Subchannel], occupancy: &Occupancy) {
    ui.horizontal_wrapped(|ui| {
        let kbps: usize = subchannels.iter().filter_map(|s| s.bitrate).sum();
        ui.label(strong(format!("{} of {TOTAL}", occupancy.used)));
        let free = TOTAL - occupancy.used;
        let largest = occupancy.free.iter().map(|f| f.1).max();
        let gaps = match (occupancy.free.len(), largest) {
            (2.., Some(largest)) => {
                format!(" in {} parts, the largest {largest}", occupancy.free.len())
            }
            _ => String::new(),
        };
        ui.weak(format!(
            "used ({:.1} %) • {free} free{gaps} • {} sub-channels with {kbps} kbit/s",
            occupancy.used as f32 / TOTAL as f32 * 100.0,
            subchannels.len(),
        ));
        for (start, size) in &occupancy.conflicts {
            let reason = if *start >= TOTAL {
                "beyond the end"
            } else {
                "assigned twice"
            };
            let text = format!("CU {start}–{}: {reason}", start + size - 1);
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
        for (color, name) in [
            (ui.visuals().hyperlink_color, "audio"),
            (ui.visuals().weak_text_color(), "data"),
            (theme::live(ui.visuals()), "playing"),
        ] {
            ui.colored_label(color, "■");
            ui.weak(name);
        }
    });
}

fn show_block(
    ui: &Ui,
    state: &State,
    view: &View,
    rect: Rect,
    response: &Response,
    carried: &[&Component],
) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    let playing = carried.iter().any(|c| state.heard() == Some(c.id));
    let selected = carried.iter().any(|c| view.selected == Some(c.id));
    let audio = carried.iter().any(|c| c.is_audio());
    let color = match (carried.is_empty(), playing, audio) {
        (true, ..) => visuals.warn_fg_color,
        (_, true, _) => theme::live(visuals),
        (_, _, true) => visuals.hyperlink_color,
        _ => visuals.weak_text_color(),
    };
    let strength = if selected || playing {
        0.6
    } else if response.hovered() {
        0.5
    } else {
        0.35
    };
    painter.rect_filled(
        rect,
        theme::RADIUS,
        visuals.window_fill.lerp_to_gamma(color, strength),
    );
    if !audio {
        hatch(&painter, rect, color);
    }
    if selected {
        let stroke = Stroke::new(1.5, visuals.text_color());
        painter.rect_stroke(rect, theme::RADIUS, stroke, StrokeKind::Inside);
    }
    if let (Some(component), 30.0..) = (carried.first(), rect.width()) {
        let text = rect.shrink2(vec2(4.0, 0.0));
        painter
            .with_clip_rect(text.intersect(painter.clip_rect()))
            .text(
                text.left_center(),
                Align2::LEFT_CENTER,
                component.short(),
                FontId::proportional(10.0),
                visuals.text_color(),
            );
    }
}

/// Diagonal lines. The painter clips them.
fn hatch(painter: &Painter, rect: Rect, color: Color32) {
    const DISTANCE: f32 = 5.0;
    let height = rect.height();
    let mut x = rect.left() - height;
    while x < rect.right() {
        let line = [pos2(x, rect.bottom()), pos2(x + height, rect.top())];
        painter.line_segment(line, (1.0, color.gamma_multiply(0.6)));
        x += DISTANCE;
    }
}

fn scale(ui: &mut Ui) {
    const STEP: usize = 108;
    let size = vec2(ui.available_width(), 12.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    for cu in (0..=TOTAL).step_by(STEP) {
        let x = rect.left() + cu as f32 / TOTAL as f32 * rect.width();
        let align = match cu {
            0 => Align2::LEFT_CENTER,
            TOTAL => Align2::RIGHT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        let font = FontId::proportional(9.0);
        let color = ui.visuals().weak_text_color();
        let position = pos2(x, rect.center().y);
        ui.painter()
            .text(position, align, cu.to_string(), font, color);
    }
}

fn describe(ui: &mut Ui, subchannel: &Subchannel, carried: &[&Component]) {
    if carried.is_empty() {
        ui.label(strong("Not used by a service"));
    }
    for component in carried {
        ui.label(strong(component.label));
        ui.label(component.format());
    }
    let start = subchannel.start.unwrap_or_default();
    let size = subchannel.size.unwrap_or_default();
    let last = (start + size).saturating_sub(1);
    ui.weak(format!(
        "Sub-channel {} • CU {start}–{last} ({size})",
        subchannel.id
    ));
    let protection = subchannel.pl.as_deref().unwrap_or("protection unknown");
    match subchannel.bitrate {
        Some(kbps) => ui.weak(format!("{protection} • {kbps} kbit/s")),
        None => ui.weak(protection),
    };
}

fn tiles(
    ui: &mut Ui,
    state: &State,
    recording: &Recording,
    components: &[Component],
    view: &mut View,
    commands: &mut Vec<Command>,
) {
    let audio: Vec<_> = components.iter().filter(|c| c.is_audio()).collect();
    let connected = state.link != Link::Disconnected;
    if connected {
        view.meters
            .retain(|id, _| audio.iter().any(|c| c.id == *id));
    }
    let available = ui.available_width();
    let columns = (((available + SPACING) / (TILE.x + SPACING)) as usize).max(1);
    let width = (available - SPACING * (columns - 1) as f32) / columns as f32;
    ui.spacing_mut().item_spacing = vec2(SPACING, SPACING);
    for row in audio.chunks(columns) {
        ui.horizontal(|ui| {
            for component in row {
                let (rect, response) = ui.allocate_exact_size(vec2(width, TILE.y), Sense::click());
                if ui.is_rect_visible(rect) {
                    if connected {
                        view.tiles_shown = true;
                        let level = recording.latest_level(component.id);
                        view.meters.entry(component.id).or_default().follow(level);
                    }
                    tile(ui, state, component, rect, &response, view);
                }
                if response.clicked() {
                    view.selected = Some(component.id);
                }
                if response.double_clicked() {
                    commands.push(Command::Play(component.id));
                }
                if !connected {
                    response.on_hover_text("Double-click to connect and play");
                }
            }
        });
    }
}

fn tile(
    ui: &mut Ui,
    state: &State,
    component: &Component,
    rect: Rect,
    response: &Response,
    view: &mut View,
) {
    const SLIDE: egui::Vec2 = vec2(101.0, 76.0);
    const METER_WIDTH: f32 = 8.0;
    let selected = view.selected == Some(component.id);
    let playing = state.heard() == Some(component.id);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, component.label));

    let visuals = ui.visuals().clone();
    let fill = if response.hovered() {
        visuals.extreme_bg_color
    } else {
        visuals.window_fill
    };
    let stroke = match (playing, selected || response.has_focus()) {
        (true, _) => Stroke::new(1.5, theme::live(&visuals)),
        (_, true) => Stroke::new(1.5, visuals.hyperlink_color),
        _ => visuals.window_stroke,
    };
    ui.painter()
        .rect(rect, theme::RADIUS, fill, stroke, StrokeKind::Inside);

    let inner = rect.shrink(10.0);
    let pad = state.pad.get(&component.id.scid);
    let image = Rect::from_min_size(inner.min, SLIDE);
    let mut slide = ui.new_child(
        UiBuilder::new()
            .max_rect(image)
            .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
    );
    let picture = pad.and_then(|p| p.sls.as_ref()).map(|s| &s.picture);
    let shown = picture.is_some_and(|p| view.textures.show(&mut slide, p, SLIDE));
    if !shown {
        let place = Rect::from_center_size(image.center(), egui::Vec2::splat(SLIDE.y));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(place));
        logo(&mut ui, state, &mut view.textures, component, SLIDE.y);
    }

    let text = Rect::from_min_max(
        pos2(image.right() + 10.0, inner.top()),
        pos2(inner.right() - METER_WIDTH - 10.0, inner.bottom()),
    );
    let builder = UiBuilder::new()
        .max_rect(text)
        .layout(Layout::top_down(Align::Min));
    let mut ui = ui.new_child(builder);
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut line = |text: RichText| ui.add(Label::new(text).selectable(false).truncate());
    line(strong(component.label));
    // aligned for a table
    let format = component.format();
    let format: Vec<_> = format.split_whitespace().collect();
    line(RichText::new(format.join(" ")).small().weak());
    let stats = pad.and_then(|p| p.stats.back());
    let kbps = stats.map_or("–".to_owned(), |s| {
        format!("{:.1} kbit/s", pad::pad_kbps(s))
    });
    line(RichText::new(format!("PAD {kbps}")).small().weak());

    let dl = pad.and_then(|p| p.dl.as_ref()).map(|dl| dl.decode_label());
    let font = FontId::proportional(11.0);
    let dl = dl.unwrap_or_default().replace(['\n', '\r'], " ");
    let mut job = LayoutJob::simple(dl, font, visuals.text_color(), text.width());
    job.wrap = TextWrapping {
        max_rows: 2,
        ..job.wrap
    };
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(ui.cursor().min, galley, visuals.text_color());

    // the same service can also be in the ensemble that is connected
    let connected = state.link != Link::Disconnected;
    if let Some(meter) = view.meters.get(&component.id).filter(|_| connected) {
        let place = inner.with_min_x(inner.right() - METER_WIDTH);
        super::meter::bar(&ui.painter_at(rect), &visuals, place, meter, 0);
    }
}
