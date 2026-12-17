//! What is known about the received ensemble. Written by the backend, read by the UI.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Instant;

use dablib::dab::bus::DabEvent;
use dablib::dab::mot::{MotImage, MotProgress};
use dablib::dab::msc::PadStats;
use dablib::dab::pad::dl::DlObject;
use dablib::dab::spi::SpiServiceLogo;
use dablib::dab::spi::model::MultimediaKind;
use dablib::dab::{Ensemble, ProgrammeType, ServiceComponent, Subchannel, Transport};

use crate::analysis::Analysis;
use crate::history::{History, Seen, ServiceKey, Slide, Text};
use crate::scan::Scan;
use crate::spi::Spi;
use crate::timing::Margins;

/// PAD statistics arrive about once per second: a bit more than two minutes.
const PAD_HISTORY: usize = 130;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

/// A service component. The sub-channel alone is ambiguous: packet mode services can share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComponentId {
    pub sid: u32,
    pub scid: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
}

/// SLS limits (TS 101 499): larger images are highlighted.
const SLS_MAX_LEN: usize = 15_000;
const SLS_SIZE: [u32; 2] = [320, 240];

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Transparent with dark content: not visible on a dark background.
    pub needs_light: bool,
}

fn needs_light(rgba: &[u8]) -> bool {
    let pixels = || rgba.as_chunks::<4>().0.iter();
    if pixels().all(|[.., alpha]| *alpha > 127) {
        return false;
    }
    let visible = pixels().filter(|[.., alpha]| *alpha > 127);
    let (sum, count) = visible.fold((0, 0), |(sum, count), [r, g, b, _]| {
        (sum + u64::from(*r.max(g).max(b)), count + 1)
    });
    count > 0 && sum / count < 96
}

/// A received image, decoded for display.
pub struct Picture {
    pub md5: String,
    pub mimetype: String,
    pub len: usize,
    /// None if the data could not be decoded.
    pub pixels: Option<Arc<Pixels>>,
}

impl Picture {
    pub(crate) fn new(md5: String, mimetype: String, data: &[u8]) -> Self {
        let pixels = match decode_image(data) {
            Ok(image) => Some(Arc::new(image)),
            Err(error) => {
                tracing::warn!("Cannot decode {mimetype} image: {error}");
                None
            }
        };
        Self {
            md5,
            mimetype,
            len: data.len(),
            pixels,
        }
    }
}

impl Picture {
    pub fn dimensions(&self) -> Option<String> {
        let pixels = self.pixels.as_ref()?;
        Some(format!("{}x{}", pixels.width, pixels.height))
    }

    pub fn exceeds_sls_size(&self) -> bool {
        self.len > SLS_MAX_LEN
    }

    pub fn has_sls_dimensions(&self) -> bool {
        let pixels = self.pixels.as_ref();
        pixels.is_some_and(|p| [p.width, p.height] == SLS_SIZE)
    }
}

pub(crate) fn decode_image(data: &[u8]) -> image::ImageResult<Pixels> {
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let image = reader.decode()?.into_rgba8();
    Ok(Pixels {
        width: image.width(),
        height: image.height(),
        needs_light: needs_light(image.as_raw()),
        rgba: image.into_raw(),
    })
}

pub struct Sls {
    pub picture: Picture,
    pub click_through_url: Option<String>,
    pub alternative_location_url: Option<String>,
}

impl From<MotImage> for Sls {
    fn from(image: MotImage) -> Self {
        Self {
            picture: Picture::new(image.md5_hex(), image.mimetype, &image.data),
            click_through_url: image.click_through_url,
            alternative_location_url: image.alternative_location_url,
        }
    }
}

pub struct Logo {
    pub sid: u32,
    pub ecc: u8,
    pub picture: Picture,
    rank: u32,
}

impl Logo {
    /// A logo of an earlier run: any received one is preferred.
    pub(crate) fn cached(sid: u32, ecc: u8, picture: Picture) -> Self {
        Self {
            sid,
            ecc,
            picture,
            rank: 0,
        }
    }
}

impl From<SpiServiceLogo> for Logo {
    fn from(logo: SpiServiceLogo) -> Self {
        // prefer large square logos, as in the web UI
        let square = logo.width.is_some() && logo.width == logo.height;
        let rank = match logo.kind {
            Some(MultimediaKind::LogoUnrestricted) if square => {
                3 + u32::from(logo.width.unwrap_or(0))
            }
            Some(MultimediaKind::LogoColourSquare) => 2,
            _ => 1,
        };
        Self {
            sid: logo.sid,
            ecc: logo.ecc,
            picture: Picture::new(logo.md5, logo.mimetype, &logo.data),
            rank,
        }
    }
}

/// Programme associated data of a sub-channel.
#[derive(Default)]
pub struct Pad {
    pub dl: Option<DlObject>,
    pub sls: Option<Sls>,
    /// The SLS image being received.
    pub sls_progress: Option<MotProgress>,
    pub stats: VecDeque<PadStats>,
}

#[derive(Default)]
pub struct Stats {
    pub bytes: u64,
    pub frames: u64,
    /// EDI packets with a CRC error, not part of `frames`
    pub dropped: u64,
    pub kbps: f64,
    /// FIBs received, and those discarded because of a CRC error
    pub fibs: u64,
    pub fib_errors: u64,
    pub margins: Margins,
}

/// A service component with everything needed to list it.
pub struct Component<'a> {
    pub id: ComponentId,
    pub label: &'a str,
    pub short_label: &'a str,
    /// Programme type of the service, it applies to audio only.
    pub pty: Option<&'a ProgrammeType>,
    pub component: &'a ServiceComponent,
    pub subchannel: Option<&'a Subchannel>,
}

impl Component<'_> {
    pub fn is_audio(&self) -> bool {
        self.component.transport == Transport::StreamAudio
    }

    pub fn format(&self) -> String {
        match (&self.component.audio_format, self.component.transport) {
            (Some(format), _) => format.to_string(),
            (None, Transport::StreamAudio) => "-".into(),
            (None, _) => format!("data {}", self.user_apps()),
        }
    }

    /// The short label, or the label if there is none.
    pub fn short(&self) -> &str {
        match self.short_label.trim() {
            "" => self.label,
            short => short,
        }
    }

    pub fn user_apps(&self) -> String {
        let apps: Vec<_> = self
            .component
            .user_apps
            .iter()
            .map(|a| a.to_string())
            .collect();
        apps.join(" ")
    }

    /// Name of the programme type, or the code if it has none.
    pub fn pty(&self) -> String {
        let Some(pty) = self.pty.filter(|_| self.is_audio()) else {
            return String::new();
        };
        pty.name
            .map_or_else(|| format!("code {}", pty.code), str::to_owned)
    }

    pub fn language(&self) -> String {
        self.component
            .language
            .as_ref()
            .map(|l| l.to_string())
            .unwrap_or_default()
    }
}

/// Playback of a recording.
#[derive(Clone, Debug)]
pub struct Replay {
    pub id: ComponentId,
    pub label: String,
    /// When a moment of the recording (ms) is heard.
    anchor: (Instant, i64),
    /// End of what was queued: at the live edge playback waits for more.
    end: i64,
}

impl Replay {
    pub fn new(id: ComponentId, label: String, time: i64) -> Self {
        Self {
            id,
            label,
            anchor: (Instant::now(), time),
            end: time,
        }
    }

    pub(crate) fn set_anchor(&mut self, heard: Instant, time: i64, end: i64) {
        self.anchor = (heard, time);
        self.end = end;
    }

    /// The moment heard now, in ms of the recording.
    pub fn position(&self) -> i64 {
        let (heard, time) = self.anchor;
        let now = Instant::now();
        let ms = |duration: std::time::Duration| duration.as_millis() as i64;
        let passed = ms(now.saturating_duration_since(heard));
        (time - ms(heard.saturating_duration_since(now)) + passed).min(self.end)
    }
}

#[derive(Default)]
pub struct State {
    pub link: Link,
    pub addr: String,
    pub error: Option<String>,
    pub stats: Stats,
    pub ensemble: Option<Ensemble>,
    /// by SubChId
    pub pad: HashMap<u8, Pad>,
    pub spi: Spi,
    logos: HashMap<(u8, u32), Arc<Logo>>,
    pub playing: Option<ComponentId>,
    /// Instead of `playing`.
    pub replay: Option<Replay>,
    /// Levels of decoded audio with the time at which it is heard.
    pub levels: VecDeque<(Instant, Levels)>,
    /// Like `levels`.
    pub analysis: VecDeque<(Instant, Analysis)>,
    /// Independent of the connection.
    pub scan: Scan,
    pub history: History,
}

impl State {
    /// For showing an ensemble that is not connected, with the logos known for its services.
    pub fn offline(&self, ensemble: Ensemble) -> Self {
        let known = |(ecc, sid): &(u8, u32)| {
            ensemble.ecc.is_none_or(|e| e == *ecc)
                && ensemble.services.iter().any(|s| s.sid == *sid)
        };
        let logos = self.logos.iter().filter(|(key, _)| known(key));
        Self {
            logos: logos.map(|(key, logo)| (*key, Arc::clone(logo))).collect(),
            ensemble: Some(ensemble),
            ..Default::default()
        }
    }

    /// Forget the received ensemble. Logos are kept, they are identified by ECC and SId.
    pub fn clear_ensemble(&mut self) {
        if let Some(ensemble) = self.ensemble.take() {
            self.scan.refresh(&self.addr, ensemble);
        }
        self.pad.clear();
        self.spi = Spi::default();
        self.set_playing(None);
    }

    pub fn set_playing(&mut self, playing: Option<ComponentId>) {
        self.playing = playing;
        self.clear_measured();
    }

    /// The service that is heard, live or recorded.
    pub fn heard(&self) -> Option<ComponentId> {
        self.playing.or(self.replay.as_ref().map(|r| r.id))
    }

    /// An audio service by its sub-channel.
    pub(crate) fn audio_service(&self, scid: u8) -> Option<(ComponentId, &str)> {
        let ensemble = self.ensemble.as_ref()?;
        let service = ensemble.services.iter().find(|s| {
            let mut components = s.components.iter();
            components.any(|c| c.scid == scid && c.transport == Transport::StreamAudio)
        })?;
        let id = ComponentId {
            sid: service.sid,
            scid,
        };
        Some((id, service.label.as_deref().unwrap_or("(no label)")))
    }

    pub(crate) fn clear_measured(&mut self) {
        self.levels.clear();
        self.analysis.clear();
    }

    /// Apply a decoder event. Audio and images need more work first and are handled by the backend.
    pub fn apply(&mut self, event: DabEvent) {
        match event {
            DabEvent::EnsembleUpdated(ensemble) => self.set_ensemble(ensemble),
            DabEvent::DlObjectReceived(dl) => {
                let scid = dl.scid;
                self.record_text(&dl);
                self.pad.entry(scid).or_default().dl = Some(dl);
            }
            DabEvent::MotProgress(p) => {
                let scid = p.scid;
                self.pad.entry(scid).or_default().sls_progress = Some(p);
            }
            DabEvent::PadStatsUpdated(stats) => {
                let history = &mut self.pad.entry(stats.scid).or_default().stats;
                if history.len() == PAD_HISTORY {
                    history.pop_front();
                }
                history.push_back(stats);
            }
            DabEvent::SpiCarouselStatusUpdated(status) => self.spi.status = Some(status),
            DabEvent::SpiServiceInformationReceived(si) => {
                let scope = si.scope_id.clone().unwrap_or_default();
                self.spi.service_information.insert(scope, si);
            }
            DabEvent::SpiProgrammeInformationReceived(pi) => {
                let scope = pi.scope.as_ref().map(|s| s.to_string()).unwrap_or_default();
                let start = pi.info.scope_start.as_ref().map_or(0, |t| t.utc);
                self.spi.programme_information.insert((scope, start), pi);
            }
            DabEvent::SpiDirectoryReceived(directory) => self.spi.set_directory(directory),
            DabEvent::SpiRawObjectReceived(object) => self.spi.add_object(object),
            DabEvent::DabStatsUpdated(stats) => {
                self.stats.fibs = stats.fibs;
                self.stats.fib_errors = stats.fib_errors;
            }
            DabEvent::AacpFramesExtracted(_)
            | DabEvent::MotImageReceived(_)
            | DabEvent::SpiServiceLogoReceived(_)
            | DabEvent::MotHeaderReceived(_) => {}
        }
    }

    pub fn set_sls(&mut self, scid: u8, sls: Sls) {
        let pad = self.pad.entry(scid).or_default();
        pad.sls = Some(sls);
        pad.sls_progress = None;
    }

    pub fn set_logo(&mut self, logo: Logo) {
        if self.is_better(&logo) {
            self.logos.insert((logo.ecc, logo.sid), Arc::new(logo));
        }
    }

    pub(crate) fn is_better(&self, logo: &Logo) -> bool {
        let current = self.logos.get(&(logo.ecc, logo.sid));
        current.is_none_or(|l| l.rank <= logo.rank)
    }

    /// Where the history of a service of this ensemble is.
    pub fn history_key(&self, sid: u32) -> ServiceKey {
        let ecc = self.ensemble.as_ref().and_then(|e| e.ecc);
        (ecc.unwrap_or(0), sid)
    }

    fn history_key_of(&self, scid: u8) -> Option<ServiceKey> {
        let components = self.components();
        let component = components.iter().find(|c| c.id.scid == scid)?;
        Some(self.history_key(component.id.sid))
    }

    fn record_text(&mut self, dl: &DlObject) {
        let text = dl.decode_label();
        let Some(key) = self.history_key_of(dl.scid) else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        let tags = dl.get_dl_plus();
        let tags = tags.into_iter().map(|t| (t.kind.to_string(), t.value));
        let text = Text {
            seen: Seen::once(chrono::Utc::now().timestamp()),
            text,
            tags: tags.collect(),
        };
        self.history.add_text(key, text);
    }

    pub(crate) fn record_slide(&mut self, scid: u8, sls: &Sls, data: Vec<u8>) {
        let Some(key) = self.history_key_of(scid) else {
            return;
        };
        let links = [&sls.click_through_url, &sls.alternative_location_url];
        let slide = Slide {
            seen: Seen::once(chrono::Utc::now().timestamp()),
            md5: sls.picture.md5.clone(),
            mimetype: sls.picture.mimetype.clone(),
            len: sls.picture.len,
            dimensions: sls.picture.dimensions(),
            links: links.into_iter().flatten().cloned().collect(),
            data: Some(Arc::new(data)),
        };
        self.history.add_slide(key, slide);
    }

    fn set_ensemble(&mut self, ensemble: Ensemble) {
        let previous = self.ensemble.as_ref().and_then(|e| e.eid);
        if previous.is_some() && ensemble.eid.is_some() && previous != ensemble.eid {
            self.clear_ensemble();
        }

        let used: HashSet<u8> = ensemble
            .services
            .iter()
            .flat_map(|s| s.components.iter().map(|c| c.scid))
            .collect();
        self.pad.retain(|scid, _| used.contains(scid));
        if let Some(ecc) = ensemble.ecc {
            for service in &ensemble.services {
                self.history.set_ecc(ecc, service.sid);
            }
        }
        self.ensemble = Some(ensemble);

        // follow a service that moved to another sub-channel, stop if it is gone
        if let Some(id) = self.playing.filter(|id| self.component(*id).is_none()) {
            self.set_playing(self.primary_audio(id.sid));
        }
    }

    /// All service components, ordered by label.
    pub fn components(&self) -> Vec<Component<'_>> {
        let Some(ensemble) = &self.ensemble else {
            return Vec::new();
        };
        let mut components: Vec<_> = ensemble
            .services
            .iter()
            .flat_map(|service| {
                service.components.iter().map(|component| Component {
                    id: ComponentId {
                        sid: service.sid,
                        scid: component.scid,
                    },
                    label: service.label.as_deref().unwrap_or("(no label)"),
                    short_label: service.short_label.as_deref().unwrap_or_default(),
                    pty: service.pty.as_ref(),
                    component,
                    subchannel: ensemble.subchannels.iter().find(|s| s.id == component.scid),
                })
            })
            .collect();
        components.sort_by_cached_key(|c| (c.label.to_lowercase(), c.id.sid, c.id.scid));
        components
    }

    pub fn component(&self, id: ComponentId) -> Option<Component<'_>> {
        self.components().into_iter().find(|c| c.id == id)
    }

    pub fn primary_audio(&self, sid: u32) -> Option<ComponentId> {
        self.components()
            .iter()
            .filter(|c| c.id.sid == sid && c.is_audio())
            .max_by_key(|c| c.component.primary)
            .map(|c| c.id)
    }

    /// The selection to use: the current one if it still exists, else the same service,
    /// the one playing or the first audio service.
    pub fn valid_selection(&self, selected: Option<ComponentId>) -> Option<ComponentId> {
        let components = self.components();
        if selected.is_some_and(|id| components.iter().any(|c| c.id == id)) {
            return selected;
        }
        selected
            .and_then(|id| self.primary_audio(id.sid))
            .or(self.playing)
            .or_else(|| components.iter().find(|c| c.is_audio()).map(|c| c.id))
    }

    /// The component before / after the selected one, in the order of `components`.
    pub fn neighbour(&self, selected: Option<ComponentId>, before: bool) -> Option<ComponentId> {
        let components = self.components();
        let next = match components.iter().position(|c| Some(c.id) == selected) {
            Some(index) if before => index.saturating_sub(1),
            Some(index) => (index + 1).min(components.len() - 1),
            None => 0,
        };
        components.get(next).map(|c| c.id)
    }

    /// All images that can be shown.
    pub fn pictures(&self) -> impl Iterator<Item = &Picture> {
        let slides = self.pad.values().filter_map(|p| p.sls.as_ref());
        slides
            .map(|s| &s.picture)
            .chain(self.logos.values().map(|l| &l.picture))
    }

    pub fn logo(&self, sid: u32) -> Option<&Picture> {
        let ecc = self.ensemble.as_ref()?.ecc;
        self.logos
            .values()
            .filter(|l| l.sid == sid && ecc.is_none_or(|ecc| ecc == l.ecc))
            .max_by_key(|l| l.rank)
            .map(|l| &l.picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::ensemble;

    fn playing(eid: u16, sid: u16, scid: u8) -> State {
        let mut state = State::default();
        state.set_ensemble(ensemble(eid, &[(sid, scid)]));
        state.set_playing(state.primary_audio(sid.into()));
        assert_eq!(state.playing.unwrap().scid, scid);
        state.pad.entry(scid).or_default();
        state
    }

    #[test]
    fn lists_components_ordered_by_label() {
        let mut state = State::default();
        state.set_ensemble(ensemble(0x4001, &[(0x4002, 5), (0x4001, 9)]));
        let components = state.components();
        assert_eq!(components[0].label, "Service 4001");
        assert_eq!(components[0].id.scid, 9);
        assert!(components[0].is_audio() && components[0].subchannel.is_some());
        assert_eq!(components[1].label, "Service 4002");
    }

    #[test]
    fn shows_the_fib_errors_of_the_decoder() {
        let mut stats = dablib::dab::DabStats::new();
        (stats.fibs, stats.fib_errors) = (300, 2);
        let mut state = State::default();
        state.apply(DabEvent::DabStatsUpdated(stats));
        assert_eq!((state.stats.fibs, state.stats.fib_errors), (300, 2));
    }

    #[test]
    fn names_the_programme_type_of_audio_only() {
        let mut state = State::default();
        state.set_ensemble(ensemble(0x4001, &[(0x4001, 9)]));
        assert_eq!(state.components()[0].pty(), "Pop Music");

        let mut ensemble = state.ensemble.take().unwrap();
        ensemble.services[0].pty = Some(ProgrammeType {
            code: 31,
            name: None,
            dynamic: false,
        });
        state.set_ensemble(ensemble.clone());
        assert_eq!(state.components()[0].pty(), "code 31");

        ensemble.services[0].components[0].transport = Transport::PacketData;
        state.set_ensemble(ensemble);
        assert_eq!(state.components()[0].pty(), "");
    }

    #[test]
    fn follows_a_playing_service_to_another_subchannel_and_drops_stale_pad() {
        let mut state = playing(0x4001, 0x4f01, 5);
        state.set_ensemble(ensemble(0x4001, &[(0x4f01, 7)]));
        assert_eq!(state.playing.unwrap().scid, 7);
        assert!(state.pad.is_empty());
    }

    #[test]
    fn stops_when_the_service_left_or_the_ensemble_changed() {
        let mut state = playing(0x4001, 0x4f01, 5);
        state.set_ensemble(ensemble(0x4001, &[(0x4f02, 5)]));
        assert_eq!(state.playing, None);

        let mut state = playing(0x4001, 0x4f01, 5);
        state.set_ensemble(ensemble(0x4201, &[(0x4f01, 5)]));
        assert_eq!(state.playing, None);
        assert!(state.pad.is_empty());
    }

    #[test]
    fn keeps_the_history_of_slides_after_a_disconnect() {
        let mut state = playing(0x4001, 0x4f01, 5);
        let sls = || Sls {
            picture: Picture::new("md5".into(), "image/png".into(), b"data"),
            click_through_url: None,
            alternative_location_url: None,
        };
        for _ in 0..2 {
            state.record_slide(5, &sls(), b"data".to_vec());
        }
        // not part of the ensemble
        state.record_slide(6, &sls(), b"data".to_vec());
        let key = state.history_key(0x4f01);
        state.clear_ensemble();
        let slides = &state.history.service(key).unwrap().slides;
        assert_eq!((slides.len(), slides[0].seen.count), (1, 2));
    }

    #[test]
    fn dark_logos_with_transparency_need_a_light_background() {
        let (clear, black, white) = ([0, 0, 0, 0], [0, 0, 0, 255], [255; 4]);
        assert!(needs_light(&[clear, black].concat()));
        assert!(!needs_light(&[clear, white].concat()));
        assert!(!needs_light(&[black, white, black].concat()));
        assert!(!needs_light(&clear));
    }

    #[test]
    fn undecodable_images_are_kept_without_pixels() {
        let picture = Picture::new("md5".into(), "image/png".into(), b"<html>");
        assert!(picture.pixels.is_none());
        assert_eq!(picture.len, 6);
    }
}
