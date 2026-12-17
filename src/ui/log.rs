//! The latest log messages, as on the terminal.

use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, Label, RichText, TextEdit, Ui, vec2};
use egui_extras::{Column, TableBuilder};
use tracing::Level;

use edinburgh_app_core::logs::{Entry, logs};

use super::widgets::{caption, segmented};

pub struct LogView {
    level: Level,
    filter: String,
}

impl Default for LogView {
    fn default() -> Self {
        Self {
            level: Level::INFO,
            filter: String::new(),
        }
    }
}

pub fn show(ui: &mut Ui, view: &mut LogView) {
    // messages do not cause a repaint
    ui.ctx().request_repaint_after(Duration::from_millis(500));

    let mut copy = false;
    ui.horizontal(|ui| {
        let levels = [
            (Level::ERROR, "Error"),
            (Level::WARN, "Warning"),
            (Level::INFO, "Info"),
            (Level::DEBUG, "Debug"),
        ];
        segmented(ui, &mut view.level, &levels);
        let filter = TextEdit::singleline(&mut view.filter)
            .hint_text("Filter")
            .margin(vec2(8.0, 5.0))
            .desired_width(200.0);
        ui.add(filter);
        copy = ui.button("Copy").on_hover_text("Copy the list").clicked();
        if ui.button("Clear").clicked() {
            logs().clear();
        }
    });
    ui.add_space(4.0);

    let mut entries = logs().entries(view.level);
    let filter = view.filter.trim().to_lowercase();
    entries.retain(|e| matches(e, &filter));
    if copy {
        ui.ctx().copy_text(text(&entries));
    }
    if entries.is_empty() {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| ui.weak("no messages"));
        return;
    }

    TableBuilder::new(ui)
        .striped(true)
        .stick_to_bottom(true)
        .auto_shrink(false)
        .column(Column::exact(96.0))
        .column(Column::exact(64.0))
        .column(Column::initial(170.0).resizable(true).clip(true))
        .column(Column::remainder().clip(true))
        .header(24.0, |mut header| {
            for name in ["Time", "Level", "Source", "Message"] {
                header.col(|ui| {
                    caption(ui, name);
                });
            }
        })
        .body(|body| {
            body.rows(22.0, entries.len(), |mut row| {
                let entry = &entries[row.index()];
                row.col(|ui| {
                    ui.monospace(entry.time());
                });
                row.col(|ui| {
                    let color = color(ui, entry.level);
                    ui.colored_label(color, name(entry.level));
                });
                row.col(|ui| {
                    let source = RichText::new(&entry.target).weak();
                    ui.add(Label::new(source).truncate());
                });
                row.col(|ui| {
                    // shows the complete text when hovered
                    let message = entry.message.replace(['\n', '\r'], " ");
                    ui.add(Label::new(message).truncate());
                });
            });
        });
}

fn matches(entry: &Entry, filter: &str) -> bool {
    [&entry.message, &entry.target]
        .into_iter()
        .any(|text| text.to_lowercase().contains(filter))
}

fn text(entries: &[Arc<Entry>]) -> String {
    let lines = entries.iter().map(|e| {
        let level = name(e.level);
        format!("{} {level:<7} {} {}\n", e.time(), e.target, e.message)
    });
    lines.collect()
}

fn name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "Error",
        Level::WARN => "Warning",
        Level::INFO => "Info",
        _ => "Debug",
    }
}

fn color(ui: &Ui, level: Level) -> Color32 {
    let visuals = ui.visuals();
    match level {
        Level::ERROR => visuals.error_fg_color,
        Level::WARN => visuals.warn_fg_color,
        Level::INFO => visuals.text_color(),
        _ => visuals.weak_text_color(),
    }
}
