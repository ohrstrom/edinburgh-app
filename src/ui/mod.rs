//! Panels. They only read the state, changes are requested with commands.

pub mod audio;
pub mod connections;
pub mod detail;
pub mod directory;
pub mod ensemble;
pub mod header;
pub mod history;
pub mod icons;
pub mod log;
pub mod meter;
pub mod player;
pub mod recorder;
pub mod search;
pub mod services;
pub mod signalling;
pub mod spi;
pub mod table;
pub mod theme;
pub mod update;
pub mod widgets;

use std::collections::HashMap;

use edinburgh_app_core::meter::Meter;
use edinburgh_app_core::model::{Component, ComponentId, Picture, Pixels, State};
use egui::{ColorImage, TextureHandle, TextureOptions, Ui, Vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Service,
    Ensemble,
    Audio,
    Signalling,
    Spi,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// The connected ensemble, with its tabs.
    #[default]
    Receiver,
    Directory,
    Recorder,
    Log,
}

/// State of the UI itself.
#[derive(Default)]
pub struct View {
    pub addr: String,
    pub volume: f32,
    pub page: Page,
    pub tab: Tab,
    pub search: search::Search,
    /// A text field had the focus in the previous frame: Escape only leaves it.
    pub typing: bool,
    /// The service shown in detail, independent of the one that is playing.
    pub selected: Option<ComponentId>,
    pub meter: Meter,
    pub audio: audio::AudioView,
    /// The service whose levels the meter shows.
    pub metered: Option<ComponentId>,
    pub textures: Textures,
    pub directory: directory::Directory,
    pub connections: connections::Connections,
    pub log: log::LogView,
    pub recorder: recorder::RecorderView,
    pub spi: spi::SpiView,
    pub services: ensemble::Services,
    /// Levels on the tiles.
    pub meters: HashMap<ComponentId, Meter>,
    pub list: services::ServiceList,
    /// Tiles were painted in this frame, they need the levels of all services.
    pub tiles_shown: bool,
    /// The levels of all services are measured for this view.
    pub monitored: bool,
    /// The service tab shows the history instead of the latest content.
    pub history: bool,
    pub update: update::UpdateView,
    /// The slide of the history shown in full size.
    pub slide: Option<edinburgh_app_core::history::Slide>,
}

impl View {
    pub fn open(&mut self, tab: Tab) {
        self.page = Page::Receiver;
        self.tab = tab;
    }
}

/// Uploaded images by MD5, kept as long as they are shown.
#[derive(Default)]
pub struct Textures {
    /// None: cannot be decoded
    images: HashMap<String, (Option<TextureHandle>, bool)>,
    /// Images decoded in this frame.
    decoded: usize,
}

/// More would be noticeable when many slides come into view at once.
const MAX_DECODED_PER_FRAME: usize = 3;

fn upload(ctx: &egui::Context, md5: &str, pixels: &Pixels) -> TextureHandle {
    let size = [pixels.width as usize, pixels.height as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, &pixels.rgba);
    ctx.load_texture(md5, image, TextureOptions::LINEAR)
}

impl Textures {
    fn get(&mut self, ctx: &egui::Context, picture: &Picture) -> Option<&TextureHandle> {
        let pixels = picture.pixels.as_ref()?;
        let entry = self.images.entry(picture.md5.clone());
        let (texture, used) =
            entry.or_insert_with(|| (Some(upload(ctx, &picture.md5, pixels)), true));
        *used = true;
        texture.as_ref()
    }

    /// For images that are only decoded when they are shown. None while waiting for that, or if
    /// it fails.
    pub fn get_or_decode(
        &mut self,
        ctx: &egui::Context,
        md5: &str,
        decode: impl FnOnce() -> Option<Pixels>,
    ) -> Option<&TextureHandle> {
        if !self.images.contains_key(md5) {
            if self.decoded == MAX_DECODED_PER_FRAME {
                ctx.request_repaint();
                return None;
            }
            self.decoded += 1;
            let texture = decode().map(|pixels| upload(ctx, md5, &pixels));
            self.images.insert(md5.to_owned(), (texture, true));
        }
        let (texture, used) = self.images.get_mut(md5)?;
        *used = true;
        texture.as_ref()
    }

    pub fn remove_unused(&mut self) {
        self.images.retain(|_, (_, used)| std::mem::take(used));
        self.decoded = 0;
    }

    /// Show an image scaled down to fit. Returns false if there is nothing to show.
    pub fn show(&mut self, ui: &mut Ui, picture: &Picture, max_size: Vec2) -> bool {
        let Some(texture) = self.get(ui.ctx(), picture) else {
            return false;
        };
        ui.add(egui::Image::new(texture).max_size(max_size));
        true
    }
}

/// Logo of a service, or its initial as long as there is none.
pub fn logo(ui: &mut Ui, state: &State, textures: &mut Textures, service: &Component, size: f32) {
    logo_of(ui, state, textures, service.id.sid, service.label, size);
}

pub fn logo_of(
    ui: &mut Ui,
    state: &State,
    textures: &mut Textures,
    sid: u32,
    label: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if let Some(logo) = state.logo(sid) {
        if ui.visuals().dark_mode && logo.pixels.as_ref().is_some_and(|p| p.needs_light) {
            ui.painter()
                .rect_filled(rect, theme::RADIUS, egui::Color32::WHITE);
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        if textures.show(&mut ui, logo, rect.size()) {
            return;
        }
    }
    initial(ui, rect, label);
}

/// In place of a logo.
pub fn initial(ui: &Ui, rect: egui::Rect, label: &str) {
    let visuals = ui.visuals();
    let (fill, color) = (visuals.widgets.hovered.bg_fill, visuals.weak_text_color());
    ui.painter().rect_filled(rect, theme::RADIUS, fill);
    let initial: String = label.chars().take(1).collect();
    let font = egui::FontId::new(rect.height() * 0.45, theme::semibold());
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        font,
        color,
    );
}

/// Rows of names and values.
pub fn properties<'a>(
    ui: &mut Ui,
    id: &str,
    rows: impl IntoIterator<Item = (impl Into<String>, impl AsRef<str> + 'a)>,
) {
    egui::Grid::new(id)
        .num_columns(2)
        .min_col_width(100.0)
        .min_row_height(0.0)
        .show(ui, |ui| {
            for (name, value) in rows {
                ui.weak(name.into());
                ui.label(value.as_ref());
                ui.end_row();
            }
        });
}
