//! All service components with their technical parameters.

use edinburgh_app_core::format::size;
use edinburgh_app_core::pad::average_pad_kbps;
use egui::{Align, Layout, ScrollArea, Sense, Ui};
use egui_extras::{Column, TableBuilder};

use super::View;
use super::widgets::caption;
use edinburgh_app_core::backend::Command;
use edinburgh_app_core::model::{Picture, State};

const COLUMNS: [&str; 14] = [
    "SC", "SId", "Label", "Short", "Language", "PTY", "Prot.", "CUs", "SA", "kbit/s", "Format",
    "PAD", "DL", "SLS",
];

pub fn show(
    ui: &mut Ui,
    state: &State,
    view: &mut View,
    commands: &mut Vec<Command>,
    scroll: bool,
) {
    let mut components = state.components();
    components.sort_by_key(|c| c.id.scid);

    ScrollArea::horizontal().show(ui, |ui| {
        TableBuilder::new(ui)
            .striped(true)
            .vscroll(scroll)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .columns(Column::auto(), COLUMNS.len() - 1)
            .column(Column::remainder().at_least(250.0))
            .header(28.0, |mut header| {
                for name in COLUMNS {
                    header.col(|ui| {
                        caption(ui, name);
                    });
                }
            })
            .body(|body| {
                body.rows(28.0, components.len(), |mut row| {
                    let component = &components[row.index()];
                    let id = component.id;
                    let pad = state.pad.get(&id.scid).filter(|_| component.is_audio());
                    let subchannel = component.subchannel;
                    let number = |n: Option<usize>| n.map(|n| n.to_string()).unwrap_or_default();
                    let dl = match pad.and_then(|p| p.dl.as_ref()) {
                        Some(dl) if dl.is_dl_plus() => "DL+",
                        Some(_) => "DL",
                        None => "",
                    };

                    row.set_selected(view.selected == Some(id));
                    for text in [
                        id.scid.to_string(),
                        format!("0x{:04X}", id.sid),
                        component.label.to_owned(),
                        component.short_label.to_owned(),
                        component.language(),
                        component.pty(),
                        subchannel.and_then(|s| s.pl.clone()).unwrap_or_default(),
                        number(subchannel.and_then(|s| s.size)),
                        number(subchannel.and_then(|s| s.start)),
                        number(subchannel.and_then(|s| s.bitrate)),
                        component.format(),
                        pad.and_then(|p| average_pad_kbps(p.stats.iter()))
                            .map(|kbps| format!("{kbps:.1}"))
                            .unwrap_or_default(),
                        dl.to_owned(),
                    ] {
                        row.col(|ui| {
                            // data
                            if !component.is_audio() {
                                ui.visuals_mut().override_text_color =
                                    Some(ui.visuals().weak_text_color());
                            }
                            cell(ui, text, false);
                        });
                    }
                    row.col(|ui| {
                        if let Some(sls) = pad.and_then(|p| p.sls.as_ref()) {
                            picture(ui, &sls.picture);
                        }
                    });

                    let response = row.response();
                    if response.clicked() {
                        view.selected = Some(id);
                    }
                    if response.double_clicked() && component.is_audio() {
                        commands.push(Command::Play(id));
                    }
                });
            });
    });
}

// not selectable: the text would take the clicks of the row
fn cell(ui: &mut Ui, text: String, error: bool) {
    let mut text = egui::RichText::new(text);
    if error {
        text = text.color(ui.visuals().error_fg_color);
    }
    ui.add(egui::Label::new(text).selectable(false).extend());
}

fn picture(ui: &mut Ui, picture: &Picture) {
    let dimensions = picture.dimensions().unwrap_or_else(|| "invalid".into());
    cell(ui, picture.mimetype.clone(), false);
    cell(ui, size(picture.len as u64), picture.exceeds_sls_size());
    cell(ui, dimensions, !picture.has_sls_dimensions());
}
