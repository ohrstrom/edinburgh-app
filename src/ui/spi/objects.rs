//! Everything in the carousel, as announced and as received.

use std::sync::Arc;

use egui::{
    Align, Color32, Image, Label, Layout, RichText, ScrollArea, Sense, TextStyle, Ui, vec2,
};
use egui_extras::{Column, TableBuilder};

use edinburgh_app_core::format::size;
use edinburgh_app_core::model::State;
use edinburgh_app_core::spi::{Problem, Spi, SpiObject, type_name};

use super::super::widgets::{caption, segmented};
use super::super::{View, properties};
use super::{Text, checkerboard, half, halves, message};

const COLUMNS: [&str; 5] = ["TID", "Name", "Type", "Size", "Service"];

pub fn show(ui: &mut Ui, state: &State, view: &mut View) {
    let spi = &state.spi;
    if spi.objects.is_empty() {
        message(ui, "nothing received yet");
        return;
    }
    let [list, detail] = halves(ui, 0.55);
    half(ui, "list", list, |ui| table(ui, spi, view));
    half(ui, "detail", detail, |ui| {
        let id = view.spi.object;
        match id.and_then(|id| Some((id, spi.objects.get(&id)?))) {
            Some((id, object)) => content(ui, spi, view, id, object),
            None => message(ui, "select an object to see its content"),
        }
    });
}

/// Objects with problems first, as these are what one looks for, then by name.
fn order(spi: &Spi) -> Vec<(u16, &SpiObject)> {
    let mut objects: Vec<_> = spi.objects.iter().map(|(id, o)| (*id, o)).collect();
    objects.sort_by_key(|(id, o)| {
        let is_image = o.content_type.starts_with("2/");
        (o.problem.is_none(), is_image, &o.content_name, *id)
    });
    objects
}

fn table(ui: &mut Ui, spi: &Spi, view: &mut View) {
    let objects = order(spi);
    let uses = spi.uses();
    let height = ui.available_height();
    TableBuilder::new(ui)
        .striped(true)
        .sense(Sense::click())
        .auto_shrink(false)
        .max_scroll_height(height)
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::exact(52.0))
        .column(Column::remainder().at_least(110.0).clip(true))
        .column(Column::exact(54.0))
        .column(Column::exact(74.0))
        .column(Column::remainder().at_least(80.0).clip(true))
        .header(24.0, |mut header| {
            for name in COLUMNS {
                header.col(|ui| {
                    caption(ui, name);
                });
            }
        })
        .body(|body| {
            body.rows(24.0, objects.len(), |mut row| {
                let (id, object) = objects[row.index()];
                row.set_selected(view.spi.object == Some(id));
                let used = uses.get(object.content_name.as_str());
                for text in [
                    id.to_string(),
                    object.content_name.clone(),
                    object.content_type.clone(),
                    size(object.size as u64),
                    used.cloned().unwrap_or_default(),
                ] {
                    row.col(|ui| {
                        let mut text = RichText::new(text);
                        if let Some(problem) = &object.problem {
                            text = text.color(color(ui, problem));
                        } else if object.body.is_none() {
                            text = text.weak();
                        }
                        // not selectable: the text would take the clicks of the row
                        ui.add(Label::new(text).selectable(false).truncate());
                    });
                }
                if row.response().clicked() {
                    view.spi.object = Some(id);
                }
            });
        });
}

fn color(ui: &Ui, problem: &Problem) -> Color32 {
    match problem.invalid {
        true => ui.visuals().error_fg_color,
        false => ui.visuals().warn_fg_color,
    }
}

fn content(ui: &mut Ui, spi: &Spi, view: &mut View, id: u16, object: &SpiObject) {
    let name = match object.content_name.as_str() {
        "" => "(no name)",
        name => name,
    };
    ui.add(Label::new(RichText::new(name).heading()).truncate());
    if let Some(problem) = &object.problem {
        ui.colored_label(color(ui, problem), &problem.text);
    }
    let kind = type_name(&object.content_type);
    let mut rows = vec![
        ("TransportId", id.to_string()),
        ("Type", format!("{}  {kind}", object.content_type)),
        ("Content", object.detected.to_owned()),
        ("Size", size(object.size as u64)),
    ];
    let uses = spi.uses().remove(object.content_name.as_str());
    rows.extend(uses.map(|uses| ("Logo of", uses)));
    rows.retain(|(_, value)| !value.is_empty());

    let Some(body) = &object.body else {
        properties(ui, "object", rows);
        message(ui, "announced, but not received yet");
        return;
    };
    let key = object.texture_key();
    let image = object.is_image().then(|| {
        let decode = || object.pixels();
        let texture = view.textures.get_or_decode(ui.ctx(), &key, decode);
        texture.cloned()
    });
    if let Some(Some(texture)) = &image {
        let [width, height] = texture.resolution();
        rows.push(("Dimensions", format!("{width}x{height}")));
    }
    properties(ui, "object", rows);
    ui.add_space(4.0);

    // nothing but the bytes for unknown content
    let decoded = image.is_some() || object.has_text;
    if decoded {
        segmented(ui, &mut view.spi.hex, &[(false, "Decoded"), (true, "Hex")]);
        ui.add_space(4.0);
    }
    match image {
        Some(texture) if !view.spi.hex => match texture {
            Some(texture) => {
                let available = ui.available_size().max(vec2(64.0, 64.0));
                let original = texture.resolution_vec2();
                let scale = (available / original).min_elem().min(1.0);
                let (rect, _) = ui.allocate_exact_size(original * scale, Sense::hover());
                checkerboard(ui, rect);
                Image::new(&texture).paint_at(ui, rect);
            }
            None => {
                ui.weak("The image cannot be shown");
            }
        },
        _ => text(ui, view, object, body, view.spi.hex || !decoded),
    }
}

fn text(ui: &mut Ui, view: &mut View, object: &SpiObject, body: &Arc<[u8]>, hex: bool) {
    let kept = view.spi.text.take();
    let kept = kept.filter(|t| t.hex == hex && Arc::ptr_eq(&t.body, body));
    let text = kept.unwrap_or_else(|| Text {
        body: Arc::clone(body),
        hex,
        lines: match hex {
            true => object.hex(),
            false => object.text().unwrap_or_default(),
        },
    });
    let copy = ui.button("Copy").clicked();
    if copy {
        ui.ctx().copy_text(text.lines.join("\n"));
    }
    let height = ui.text_style_height(&TextStyle::Monospace);
    ScrollArea::both()
        .auto_shrink(false)
        .show_rows(ui, height, text.lines.len(), |ui, rows| {
            for line in &text.lines[rows] {
                let line = RichText::new(line).monospace();
                ui.add(Label::new(line).extend());
            }
        });
    view.spi.text = Some(text);
}
