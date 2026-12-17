//! Small building blocks from egui widgets. The colors come from the style, see `theme`.

use egui::{
    Align, Button, Color32, FontId, Frame, Label, Layout, Margin, ProgressBar, Rect, Response,
    RichText, Role, Sense, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::icons::{self, Icon};
use super::theme;

/// Content with a title on a surface of its own.
pub fn card(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(ui.visuals().window_stroke)
        .corner_radius(theme::RADIUS)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                caption(ui, title);
                ui.add_space(2.0);
            }
            // columns are justified, which would stretch the text
            ui.with_layout(Layout::top_down(Align::Min), content);
        });
}

pub fn badge(ui: &mut Ui, text: String) {
    let font = TextStyle::Small.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font, ui.visuals().text_color());
    // painted, as a frame would take the full height of the row
    let padding = vec2(6.0, 3.0);
    let (rect, response) = ui.allocate_exact_size(galley.size() + 2.0 * padding, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    let fill = ui.visuals().widgets.inactive.weak_bg_fill;
    ui.painter().rect_filled(rect, theme::RADIUS, fill);
    ui.painter()
        .galley(rect.min + padding, galley, Color32::PLACEHOLDER);
}

pub fn error(ui: &mut Ui, text: &str) {
    let color = ui.visuals().error_fg_color;
    Frame::new()
        .fill(color.gamma_multiply(0.12))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.colored_label(color, text);
        });
}

/// Small facts which keep their case, unlike a `caption`.
pub fn small(ui: &mut Ui, text: &str) -> Response {
    let text = RichText::new(text).font(FontId::proportional(11.5)).weak();
    ui.add(Label::new(text).selectable(false))
}

/// Small title of a card or column.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    ui.add(Label::new(caption_text(text).weak()).selectable(false))
}

fn caption_text(text: &str) -> RichText {
    RichText::new(text.to_uppercase())
        .font(FontId::new(10.5, theme::semibold()))
        .extra_letter_spacing(0.5)
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(theme::semibold()).strong()
}

fn primary_style(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    let accent = visuals.hyperlink_color;
    let widgets = &mut visuals.widgets;
    for (widget, fill) in [
        (&mut widgets.inactive, accent),
        (&mut widgets.hovered, accent.gamma_multiply(0.85)),
        (&mut widgets.active, accent.gamma_multiply(0.7)),
    ] {
        widget.weak_bg_fill = fill;
        widget.bg_stroke.color = fill;
        widget.fg_stroke.color = Color32::WHITE;
    }
}

/// Button for the main action.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    ui.scope(|ui| {
        primary_style(ui);
        ui.add_enabled(enabled, Button::new(text))
    })
    .inner
}

/// Like `icon_button`, for the main action.
pub fn primary_icon_button(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    size: Vec2,
    enabled: bool,
) -> Response {
    ui.scope(|ui| {
        primary_style(ui);
        ui.add_enabled_ui(enabled, |ui| icon_button(ui, icon, name, size, None))
            .inner
    })
    .inner
}

/// `name` is shown when hovered, and read by screen readers.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    size: Vec2,
    color: Option<Color32>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    let visuals = ui.style().interact(&response);
    let painter = ui.painter();
    painter.rect(
        rect,
        visuals.corner_radius,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        StrokeKind::Inside,
    );
    let color = color.unwrap_or(visuals.fg_stroke.color);
    icons::paint(painter, rect, icon, size.y * 0.38, color);
    response.on_hover_text(name)
}

/// One of several values, as joined cells. They wrap if there is not enough space.
/// Returns where the cells are.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> Vec<Rect> {
    const PADDING: f32 = 16.0;
    let height = ui.spacing().interact_size.y;
    let font = |selected| match selected {
        true => FontId::new(13.0, theme::semibold()),
        false => FontId::proportional(13.0),
    };
    let visuals = ui.visuals().clone();
    let (strong, weak) = (visuals.text_color(), visuals.weak_text_color());

    // as wide as when selected, so nothing moves. Neighbours share their border.
    let available = ui.available_width();
    let mut cells = Vec::new();
    let (mut x, mut y, mut width) = (0.0, 0.0, 0.0_f32);
    for (_, label) in options {
        let text = ui
            .painter()
            .layout_no_wrap((*label).to_owned(), font(true), strong);
        let cell = text.size().x + 2.0 * PADDING;
        if x > 0.0 && x + cell > available {
            (x, y) = (0.0, y + height - 1.0);
        }
        cells.push(Rect::from_min_size(pos2(x, y), vec2(cell, height)));
        x += cell - 1.0;
        width = width.max(x + 1.0);
    }
    let (area, _) = ui.allocate_exact_size(vec2(width, y + height), Sense::hover());

    let id = ui.next_auto_id();
    for cell in &mut cells {
        *cell = cell.translate(area.min.to_vec2());
    }
    for (n, ((option, label), rect)) in options.iter().zip(cells.iter().copied()).enumerate() {
        let response = ui.interact(rect, id.with(("cell", n)), Sense::click());
        if response.clicked() {
            *value = *option;
        }
        let selected = *value == *option;
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, *label));
        let (fill, color) = match (selected, response.hovered()) {
            (true, _) => (visuals.extreme_bg_color, strong),
            (_, true) => (visuals.extreme_bg_color, strong),
            _ => (visuals.window_fill, weak),
        };
        let border = match response.has_focus() {
            true => visuals.hyperlink_color,
            false => theme::outline(&visuals),
        };
        let painter = ui.painter();
        painter.rect(rect, theme::RADIUS, fill, (1.0, border), StrokeKind::Inside);
        if selected {
            let line = rect.with_min_y(rect.bottom() - 2.0);
            painter.rect_filled(line, 0, visuals.hyperlink_color);
        }
        let text = painter.layout_no_wrap((*label).to_owned(), font(selected), color);
        painter.galley(rect.center() - text.size() / 2.0, text, color);
    }
    cells
}

/// Behind an entry of a list that is selected or under the pointer.
pub fn row_background(ui: &Ui, rect: Rect, selected: bool, hovered: bool) {
    let visuals = ui.visuals();
    if selected || hovered {
        let fill = visuals.extreme_bg_color;
        ui.painter().rect_filled(rect, theme::RADIUS, fill);
    }
    if selected {
        let mark = rect.with_max_x(rect.left() + 3.0);
        ui.painter().rect_filled(mark, 0, visuals.hyperlink_color);
    }
}

pub fn progress(ui: &mut Ui, received: usize, total: usize) {
    let ratio = received as f32 / total.max(1) as f32;
    let color = theme::mark(ui.visuals());
    // leaves room for a text beside it
    let width = (ui.available_width() * 0.5).min(200.0);
    ui.add(
        ProgressBar::new(ratio)
            .desired_width(width)
            .desired_height(6.0)
            .fill(color),
    );
}
