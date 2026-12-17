//! Slides and dynamic labels received earlier from the selected service.

use egui::{Align, Image, Layout, Modal, RichText, ScrollArea, Sense, Ui, vec2};

use edinburgh_app_core::backend::Command;
use edinburgh_app_core::format::{self, clock, is_web_url, size, time_of_day};
use edinburgh_app_core::history::{History, Seen, Slide, Text};
use edinburgh_app_core::model::State;

use super::widgets::{caption, card};
use super::{View, properties};

pub fn show(ui: &mut Ui, state: &State, view: &mut View, commands: &mut Vec<Command>, sid: u32) {
    let key = state.history_key(sid);
    let Some(service) = state.history.service(key) else {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| ui.weak("nothing received yet"));
        return;
    };

    let title = format!("Slides ({})", service.slides.len());
    card(ui, &title, |ui| {
        if service.slides.is_empty() {
            ui.weak("none");
            return;
        }
        ScrollArea::horizontal().id_salt("slides").show(ui, |ui| {
            ui.horizontal(|ui| {
                for slide in &service.slides {
                    thumbnail(ui, &state.history, view, slide);
                }
            });
        });
    });

    let title = format!("Dynamic labels ({})", service.texts.len());
    card(ui, &title, |ui| {
        if service.texts.is_empty() {
            ui.weak("none");
        }
        texts(ui, &service.texts);
    });
    ui.add_space(8.0);
    if ui.button("Clear history of this service").clicked() {
        commands.push(Command::ClearHistory(key));
    }
    enlarged(ui, &state.history, view);
}

/// By day, with the times in a column of their own.
fn texts<'a>(ui: &mut Ui, texts: impl IntoIterator<Item = &'a Text>) {
    const TIME: f32 = 72.0;
    const COUNT: f32 = 40.0;
    let mut day = String::new();
    for text in texts {
        let this_day = format::day(text.seen.first);
        if this_day != day {
            ui.add_space(if day.is_empty() { 2.0 } else { 12.0 });
            caption(ui, &this_day);
            ui.add_space(2.0);
            day = this_day;
        } else {
            // a line between the entries
            let x = ui.max_rect().x_range();
            let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
            ui.painter().hline(x, ui.cursor().top(), stroke);
        }
        ui.add_space(5.0);
        ui.horizontal_top(|ui| {
            let column = |width| vec2(width, 0.0);
            let layout = Layout::top_down(Align::Min);
            ui.allocate_ui_with_layout(column(TIME), layout, |ui| {
                ui.set_min_width(TIME);
                // smaller than the text: on the same line
                ui.add_space(1.0);
                let time = time_of_day(text.seen.first * 1000);
                let time = RichText::new(time).monospace().size(12.0).weak();
                ui.label(time).on_hover_text(times(&text.seen));
            });
            let width = (ui.available_width() - COUNT).max(100.0);
            ui.allocate_ui_with_layout(column(width), layout, |ui| {
                ui.set_min_width(width);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(&text.text);
                let tags = text.tags.iter().map(|(kind, tag)| format!("{kind}: {tag}"));
                let tags = tags.collect::<Vec<_>>().join("  •  ");
                if !tags.is_empty() {
                    ui.label(RichText::new(tags).small().weak());
                }
            });
            if text.seen.count > 1 {
                ui.weak(format!("{}×", text.seen.count))
                    .on_hover_text(times(&text.seen));
            }
        });
        ui.add_space(5.0);
    }
}

fn times(seen: &Seen) -> String {
    if seen.count == 1 {
        return clock(seen.first);
    }
    format!(
        "{} – {}, received {}×",
        clock(seen.first),
        clock(seen.last),
        seen.count
    )
}

fn thumbnail(ui: &mut Ui, history: &History, view: &mut View, slide: &Slide) {
    const SIZE: egui::Vec2 = vec2(160.0, 120.0);
    ui.allocate_ui_with_layout(
        vec2(SIZE.x, SIZE.y + 20.0),
        Layout::top_down(egui::Align::Min),
        |ui| {
            let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
            response.widget_info(|| {
                let label = format!("Slide {}", clock(slide.seen.first));
                egui::WidgetInfo::labeled(egui::Role::Button, true, label)
            });
            if ui.is_rect_visible(rect) {
                let fill = ui.visuals().extreme_bg_color;
                ui.painter().rect_filled(rect, super::theme::RADIUS, fill);
                let decode = || history.pixels(slide);
                let texture = view.textures.get_or_decode(ui.ctx(), &slide.md5, decode);
                if let Some(texture) = texture {
                    let original = texture.resolution_vec2();
                    let scale = (SIZE / original).min_elem().min(1.0);
                    let fitted = egui::Rect::from_center_size(rect.center(), original * scale);
                    Image::new(texture).paint_at(ui, fitted);
                }
                if response.hovered() || response.has_focus() {
                    let stroke = egui::Stroke::new(2.0, ui.visuals().hyperlink_color);
                    let kind = egui::StrokeKind::Inside;
                    ui.painter().rect_stroke(rect, 4, stroke, kind);
                }
            }
            if response.on_hover_text(times(&slide.seen)).clicked() {
                view.slide = Some(slide.clone());
            }
            let mut caption = clock(slide.seen.first);
            if slide.seen.count > 1 {
                caption += &format!("  {}×", slide.seen.count);
            }
            ui.label(RichText::new(caption).small().weak());
        },
    );
}

/// The slide chosen, in front of everything.
pub fn enlarged(ui: &mut Ui, history: &History, view: &mut View) {
    let Some(slide) = &view.slide else {
        return;
    };
    let modal = Modal::new(egui::Id::unique("slide")).show(ui.ctx(), |ui| {
        let decode = || history.pixels(slide);
        match view.textures.get_or_decode(ui.ctx(), &slide.md5, decode) {
            Some(texture) => {
                ui.add(Image::new(texture).max_size(vec2(640.0, 480.0)));
            }
            None => {
                ui.weak("The image cannot be shown");
            }
        }
        let mut rows = vec![
            ("Received", times(&slide.seen)),
            ("Type", slide.mimetype.clone()),
            ("Size", size(slide.len as u64)),
        ];
        rows.extend(slide.dimensions.clone().map(|d| ("Dimensions", d)));
        rows.push(("MD5", slide.md5.clone()));
        properties(ui, "slide", rows);
        for url in &slide.links {
            if is_web_url(url) {
                ui.hyperlink(url);
            } else {
                ui.label(url);
            }
        }
        ui.button("Close").clicked()
    });
    if modal.inner || modal.should_close() {
        view.slide = None;
    }
}
