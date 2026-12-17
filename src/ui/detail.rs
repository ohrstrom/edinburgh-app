//! Selected service: properties, DL / DL+, SLS and PAD usage.

use std::collections::VecDeque;

use dablib::dab::msc::PadStats;
use edinburgh_app_core::format::{is_web_url, size};
use edinburgh_app_core::pad::{CATEGORIES, Category, faults, pad_kbps, total_kbps};
use egui::{Align, Color32, Layout, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};

use super::widgets::{card, progress, segmented};
use super::{View, history, logo, properties};
use edinburgh_app_core::backend::Command;
use edinburgh_app_core::model::{Component, Pad, State};

/// Width from which the slideshow is beside the texts.
const TWO_COLUMNS: f32 = 640.0;

pub fn show(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>) {
    let Some(component) = view.selected.and_then(|id| state.component(id)) else {
        ui.centered_and_justified(|ui| ui.weak("no service selected"));
        return;
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            logo(ui, state, &mut view.textures, &component, 64.0);
            // padded for the columns of the CLI
            let format = component.format();
            let format: Vec<_> = format.split_whitespace().collect();
            ui.vertical(|ui| {
                ui.heading(component.label);
                ui.weak(format!(
                    "{}  •  0x{:04X}  •  {}",
                    component.short_label,
                    component.id.sid,
                    format.join(" ")
                ));
            });
        });
        ui.add_space(4.0);
        segmented(ui, &mut view.history, &[(false, "Now"), (true, "History")]);
        if view.history {
            history::show(ui, state, view, commands, component.id.sid);
            return;
        }

        let pad = state.pad.get(&component.id.scid);
        if !component.is_audio() {
            card(ui, "Technical", |ui| technical(ui, &component));
            return;
        }
        if ui.available_width() >= TWO_COLUMNS {
            ui.columns(2, |columns| {
                slideshow(&mut columns[0], &component, pad, view);
                dynamic_label(&mut columns[1], pad);
                card(&mut columns[1], "Technical", |ui| technical(ui, &component));
            });
        } else {
            slideshow(ui, &component, pad, view);
            dynamic_label(ui, pad);
            card(ui, "Technical", |ui| technical(ui, &component));
        }
        if let Some(pad) = pad.filter(|p| !p.stats.is_empty()) {
            card(ui, "PAD", |ui| {
                pad_chart(ui, &pad.stats);
                pad_faults(ui, &pad.stats);
            });
        }
    });
}

fn technical(ui: &mut Ui, component: &Component) {
    let dynamic = component.pty.is_some_and(|p| p.dynamic);
    let mut pty = component.pty();
    if dynamic && !pty.is_empty() {
        pty += " (dynamic)";
    }
    let mut rows = vec![
        ("SubCh", component.id.scid.to_string()),
        ("Language", component.language()),
        ("Programme type", pty),
        ("Applications", component.user_apps()),
    ];
    if let Some(s) = component.subchannel {
        rows.push(("Protection", s.pl.clone().unwrap_or_default()));
        rows.push((
            "Capacity",
            format!(
                "{} CU from {} • {} kbit/s",
                s.size.unwrap_or(0),
                s.start.unwrap_or(0),
                s.bitrate.unwrap_or(0)
            ),
        ));
    }
    rows.retain(|(_, value)| !value.is_empty());
    properties(ui, "technical", rows);
}

fn dynamic_label(ui: &mut Ui, pad: Option<&Pad>) {
    card(ui, "Dynamic label", |ui| {
        let Some(dl) = pad.and_then(|p| p.dl.as_ref()) else {
            ui.weak("nothing received yet");
            return;
        };
        ui.label(RichText::new(dl.decode_label()).size(16.0));
        let tags = dl.get_dl_plus();
        if !tags.is_empty() {
            ui.add_space(4.0);
            let rows = tags.iter().map(|tag| (tag.kind.to_string(), &tag.value));
            properties(ui, "dl_plus", rows);
        }
    });
}

fn slideshow(ui: &mut Ui, component: &Component, pad: Option<&Pad>, view: &mut View) {
    card(ui, "Slideshow", |ui| match pad {
        Some(pad) if pad.sls.is_some() || pad.sls_progress.is_some() => {
            slideshow_content(ui, pad, view);
        }
        _ if component.user_apps().contains("SLS") => {
            ui.weak("nothing received yet");
        }
        _ => {
            ui.weak("not signalled by this service");
        }
    });
}

fn slideshow_content(ui: &mut Ui, pad: &Pad, view: &mut View) {
    if let Some(sls) = &pad.sls {
        let picture = &sls.picture;
        if !view.textures.show(ui, picture, vec2(640.0, 480.0)) {
            let color = ui.visuals().error_fg_color;
            ui.colored_label(color, "The image cannot be decoded");
        }
        let dimensions = picture
            .dimensions()
            .map_or_else(String::new, |d| format!(" • {d}"));
        ui.weak(format!(
            "{}{dimensions} • {}",
            picture.mimetype,
            size(picture.len as u64)
        ))
        .on_hover_text(format!("MD5 {}", picture.md5));
        for url in [&sls.click_through_url, &sls.alternative_location_url]
            .into_iter()
            .flatten()
        {
            if is_web_url(url) {
                ui.hyperlink(url);
            } else {
                ui.label(url);
            }
        }
    }
    // keep the space between two slides, the content below would jump
    let row = vec2(ui.available_width(), 20.0);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(row);
        if let Some(next) = &pad.sls_progress {
            let (received, total) = (next.received as u64, next.total as u64);
            progress(ui, next.received, next.total);
            ui.weak(format!("next: {} / {}", size(received), size(total)));
        }
    });
}

fn color(category: &Category) -> Color32 {
    let [r, g, b] = category.rgb;
    Color32::from_rgb(r, g, b)
}

/// Stacked bars, one per PadStats event, the latest on the right.
fn pad_chart(ui: &mut Ui, history: &VecDeque<PadStats>) {
    const MIN_BAR_WIDTH: f32 = 4.0;
    const BARS: f32 = 130.0;
    const HEIGHT: f32 = 80.0;

    let width = ui.available_width();
    let bar_width = (width / BARS).max(MIN_BAR_WIDTH);
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);

    let max = history.iter().map(pad_kbps).fold(1.0, f32::max);
    for (n, stats) in history.iter().rev().enumerate() {
        let right = rect.right() - n as f32 * bar_width;
        if right < rect.left() {
            break;
        }
        let mut bottom = rect.bottom();
        for category in &CATEGORIES {
            let top = bottom - category.kbps(stats) / max * HEIGHT;
            let bar = Rect::from_min_max(pos2(right - bar_width + 1.0, top), pos2(right, bottom));
            painter.rect_filled(bar, 0.0, color(category));
            bottom = top;
        }
    }

    if let Some(stats) = history.back() {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{:.1} of {:.0} kbit/s",
                pad_kbps(stats),
                total_kbps(stats)
            ));
            for category in &CATEGORIES {
                ui.colored_label(color(category), "■");
                ui.weak(format!("{} {:.1}", category.name, category.kbps(stats)));
            }
        });
    }
}

/// For as long as they are in the history.
fn pad_faults(ui: &mut Ui, history: &VecDeque<PadStats>) {
    let faults = faults(history.iter());
    if faults.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.weak("Faults of the encoder, last 2 minutes:");
        for fault in faults {
            let text = format!("{} × {}", fault.count, fault.name);
            ui.colored_label(ui.visuals().error_fg_color, text)
                .on_hover_text(fault.reason);
        }
    });
}
