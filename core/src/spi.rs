//! Service and programme information: what the carousel has, what was received, and how services,
//! schedules and objects belong together.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use dablib::dab::spi::binary::Document;
use dablib::dab::spi::model::{
    Bearer, Multimedia, MultimediaKind, Programme, ProgrammeInformation, ServiceInformation,
    SiService, SpiTime,
};
use dablib::dab::spi::{
    SpiCarouselStatus, SpiDirectory, SpiProgrammeInformation, SpiRawObject, SpiServiceInformation,
};

use crate::format::name;
use crate::model::{Pixels, decode_image};

/// Content types of SPI objects (TS 102 371)
const IMAGE: &str = "2/";
const SPI: &str = "7/";
const SI: &str = "7/0";
const PI: &str = "7/1";

/// Hex dumps of larger objects are cut.
const MAX_HEX: usize = 256 * 1024;

/// ECC and SId
pub type Key = (u8, u32);

/// An object of the carousel, received or only announced by its directory.
pub struct SpiObject {
    pub content_name: String,
    pub content_type: String,
    /// Content detected from the first bytes, empty if not received.
    pub detected: &'static str,
    /// As announced until it is received.
    pub size: usize,
    pub body: Option<Arc<[u8]>>,
    hash: u64,
    /// `text` has something to show.
    pub has_text: bool,
    pub problem: Option<Problem>,
}

/// What is wrong with an object.
pub struct Problem {
    pub text: String,
    /// The object cannot be used. Otherwise it is only not as announced.
    pub invalid: bool,
}

impl SpiObject {
    fn received(object: SpiRawObject, announced: Option<usize>) -> Self {
        let detected = object.detected();
        let mut hasher = DefaultHasher::new();
        object.body.hash(&mut hasher);
        let mut object = Self {
            has_text: false,
            problem: problem(&object, detected, announced),
            content_name: object.content_name.unwrap_or_default(),
            content_type: object.content_type,
            detected,
            size: object.body.len(),
            hash: hasher.finish(),
            body: Some(object.body.into()),
        };
        object.has_text = object.text().is_some();
        object
    }

    pub fn is_image(&self) -> bool {
        matches!(self.detected, "png" | "jpeg" | "gif")
    }

    /// Identifies the image.
    pub fn texture_key(&self) -> String {
        format!("spi {:016x}", self.hash)
    }

    pub fn pixels(&self) -> Option<Pixels> {
        decode_image(self.body.as_ref()?).ok()
    }

    /// The content decoded as far as possible, line by line. None for images and unknown content.
    pub fn text(&self) -> Option<Vec<String>> {
        let body = self.body.as_ref()?;
        let text = if self.content_type.starts_with(SPI) {
            let document = Document::decode(body).ok()?;
            let json = match self.content_type.as_str() {
                SI => serde_json::to_string_pretty(&ServiceInformation::from_document(&document)),
                PI => {
                    let pi = ProgrammeInformation::from_document(&document)?;
                    serde_json::to_string_pretty(&pi)
                }
                _ => return None,
            };
            json.ok()?
        } else if self.detected == "html/xml" {
            String::from_utf8_lossy(body).into_owned()
        } else {
            return None;
        };
        Some(text.lines().map(str::to_owned).collect())
    }

    pub fn hex(&self) -> Vec<String> {
        let Some(body) = &self.body else {
            return Vec::new();
        };
        let shown = &body[..body.len().min(MAX_HEX)];
        let mut lines: Vec<_> = shown
            .chunks(16)
            .enumerate()
            .map(|(n, chunk)| hex_line(n * 16, chunk))
            .collect();
        if shown.len() < body.len() {
            lines.push(format!("… {} more bytes", body.len() - shown.len()));
        }
        lines
    }
}

fn hex_line(offset: usize, bytes: &[u8]) -> String {
    let hex: String = bytes
        .iter()
        .enumerate()
        .map(|(n, b)| format!("{}{b:02x} ", if n == 8 { " " } else { "" }))
        .collect();
    let text = bytes.iter().map(|b| match b {
        b' '..=b'~' => char::from(*b),
        _ => '.',
    });
    format!("{offset:06x}  {hex:<49} {}", text.collect::<String>())
}

fn problem(object: &SpiRawObject, detected: &str, announced: Option<usize>) -> Option<Problem> {
    let invalid = |text| {
        Some(Problem {
            text,
            invalid: true,
        })
    };
    let size = object.body.len();
    if let Some(announced) = announced.filter(|a| *a != size) {
        return invalid(format!("{size} bytes, but {announced} announced"));
    }
    if object.content_type.starts_with(IMAGE) && !matches!(detected, "png" | "jpeg" | "gif") {
        return invalid("not an image".into());
    }
    let announced = match object.content_type.as_str() {
        "2/0" => "gif",
        "2/1" => "jpeg",
        "2/3" => "png",
        _ => detected,
    };
    if announced != detected {
        return Some(Problem {
            text: format!("announced as {announced}, but is {detected}"),
            invalid: false,
        });
    }
    // compressed objects (gzip) are not decoded
    let compressed = object.body.starts_with(&[0x1f, 0x8b]);
    if object.content_type.starts_with(SPI) && !compressed {
        return match Document::decode(&object.body) {
            Err(error) => invalid(format!("cannot be decoded: {error}")),
            Ok(document) if object.content_type == PI => {
                match ProgrammeInformation::from_document(&document) {
                    Some(_) => None,
                    None => invalid("has no schedule".into()),
                }
            }
            Ok(_) => None,
        };
    }
    None
}

pub fn type_name(content_type: &str) -> &'static str {
    match content_type {
        "2/0" => "GIF",
        "2/1" => "JPEG",
        "2/2" => "BMP",
        "2/3" => "PNG",
        SI => "Service information",
        PI => "Programme information",
        "7/2" => "Group information",
        _ => "",
    }
}

#[derive(Default)]
pub struct Spi {
    pub status: Option<SpiCarouselStatus>,
    /// The directory was received, so `objects` has all of them.
    pub complete_list: bool,
    /// by ScopeID
    pub service_information: BTreeMap<String, SpiServiceInformation>,
    /// by ScopeID and start of the schedule
    pub programme_information: BTreeMap<(String, i64), SpiProgrammeInformation>,
    /// by TransportId
    pub objects: BTreeMap<u16, SpiObject>,
}

/// A programme at one of its times.
pub struct Broadcast<'a> {
    pub start: SpiTime,
    /// Unix time, the start if the duration is not known.
    pub end: i64,
    pub programme: &'a Programme,
}

impl Broadcast<'_> {
    pub fn is_on_air(&self, now: i64) -> bool {
        (self.start.utc..self.end).contains(&now)
    }
}

impl Spi {
    pub(crate) fn set_directory(&mut self, directory: SpiDirectory) {
        let mut previous = std::mem::take(&mut self.objects);
        self.complete_list = true;
        for entry in directory.entries {
            let received = previous
                .remove(&entry.transport_id)
                .filter(|o| o.body.is_some());
            let object = received.unwrap_or_else(|| SpiObject {
                content_name: entry.content_name.unwrap_or_default(),
                content_type: entry.content_type,
                detected: "",
                size: entry.size,
                body: None,
                hash: 0,
                has_text: false,
                problem: None,
            });
            self.objects.insert(entry.transport_id, object);
        }
    }

    pub(crate) fn add_object(&mut self, object: SpiRawObject) {
        let id = object.transport_id;
        let known = self.objects.get(&id).filter(|o| o.body.is_none());
        let announced = known.map(|o| o.size);
        self.objects
            .insert(id, SpiObject::received(object, announced));
    }

    /// All services described, ordered by name.
    pub fn services(&self) -> Vec<&SiService> {
        let all = self.service_information.values();
        let mut services: Vec<_> = all.flat_map(|si| &si.info.services).collect();
        services.sort_by_cached_key(|s| name(&s.names).to_lowercase());
        services
    }

    pub fn service(&self, key: Key) -> Option<&SiService> {
        let mut all = self.service_information.values();
        all.find_map(|si| si.info.services.iter().find(|s| has_key(&s.bearers, key)))
    }

    pub fn object(&self, content_name: &str) -> Option<(u16, &SpiObject)> {
        let mut objects = self.objects.iter();
        let (id, object) = objects.find(|(_, o)| o.content_name == content_name)?;
        Some((*id, object))
    }

    /// Objects with the content type of programme information, received or not. None as long as the
    /// content of the carousel is not known.
    pub fn schedules(&self) -> Option<usize> {
        let count = || {
            self.objects
                .values()
                .filter(|o| o.content_type == PI)
                .count()
        };
        self.complete_list.then(count)
    }

    /// What objects are for, by name: the services using them as logo.
    pub fn uses(&self) -> BTreeMap<&str, String> {
        let mut uses: BTreeMap<&str, String> = BTreeMap::new();
        for service in self.services() {
            for multimedia in &service.multimedia {
                if let Some(url) = &multimedia.url {
                    let uses = uses.entry(url).or_default();
                    if !uses.is_empty() {
                        uses.push_str(", ");
                    }
                    uses.push_str(name(&service.names));
                }
            }
        }
        uses
    }

    /// Services with a schedule.
    pub fn scheduled(&self) -> BTreeSet<Key> {
        let mut keys = BTreeSet::new();
        for pi in self.programme_information.values() {
            for programme in &pi.info.programmes {
                for location in &programme.locations {
                    keys.extend(bearers(pi, &location.bearers).filter_map(key));
                }
            }
        }
        keys
    }

    /// The programmes of a service by time.
    pub fn schedule(&self, service: Key) -> Vec<Broadcast<'_>> {
        let mut programmes = BTreeMap::new();
        for pi in self.programme_information.values() {
            for programme in &pi.info.programmes {
                for location in &programme.locations {
                    let Some(start) = location.time else {
                        continue;
                    };
                    if bearers(pi, &location.bearers).any(|b| key(b) == Some(service)) {
                        let end = start.utc + i64::from(location.duration.unwrap_or(0));
                        // the same programme can be part of several schedules
                        let id = (start.utc, programme.short_id, name(&programme.names));
                        let broadcast = Broadcast {
                            start,
                            end,
                            programme,
                        };
                        programmes.insert(id, broadcast);
                    }
                }
            }
        }
        programmes.into_values().collect()
    }
}

/// The services a programme is for: its own, or those of the schedule.
fn bearers<'a>(
    pi: &'a SpiProgrammeInformation,
    own: &'a [Bearer],
) -> impl Iterator<Item = &'a Bearer> {
    let schedule = pi.scope.iter().chain(&pi.info.scope_services);
    own.iter().chain(schedule.filter(move |_| own.is_empty()))
}

fn key(bearer: &Bearer) -> Option<Key> {
    match bearer {
        Bearer::Dab { ecc, sid, .. } => Some((*ecc, *sid)),
        _ => None,
    }
}

fn has_key(bearers: &[Bearer], service: Key) -> bool {
    bearers.iter().any(|b| key(b) == Some(service))
}

/// ECC and SId of a service, preferably those in the ensemble with this EId.
pub fn service_key(service: &SiService, eid: Option<u16>) -> Option<Key> {
    let here = |b: &&Bearer| matches!(b, Bearer::Dab { eid: e, .. } if Some(*e) == eid);
    let bearer = service.bearers.iter().find(here);
    bearer
        .and_then(key)
        .or_else(|| service.bearers.iter().find_map(key))
}

/// Width and height a logo is meant to have. They are fixed for some kinds (TS 102 818).
pub fn declared_size(multimedia: &Multimedia) -> Option<(u32, u32)> {
    match (multimedia.width, multimedia.height, multimedia.kind) {
        (Some(width), Some(height), _) => Some((width.into(), height.into())),
        (_, _, Some(MultimediaKind::LogoColourSquare)) => Some((32, 32)),
        (_, _, Some(MultimediaKind::LogoColourRectangle)) => Some((112, 32)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::schedule;
    use dablib::dab::spi::SpiDirectoryEntry;

    fn raw(transport_id: u16, content_type: &str, body: &[u8]) -> SpiRawObject {
        SpiRawObject {
            scid: 30,
            address: 1,
            transport_id,
            content_name: Some(format!("{transport_id}")),
            content_type: content_type.into(),
            body: body.to_vec(),
        }
    }

    fn directory(entries: &[(u16, &str, usize)]) -> SpiDirectory {
        let entries = entries.iter().map(|&(id, content_type, size)| {
            let content_name = Some(id.to_string());
            SpiDirectoryEntry {
                transport_id: id,
                content_name,
                content_type: content_type.into(),
                size,
            }
        });
        SpiDirectory {
            scid: 30,
            address: 1,
            transport_id: 1,
            entries: entries.collect(),
        }
    }

    #[test]
    fn lists_announced_objects_and_follows_the_directory() {
        let mut spi = Spi::default();
        assert_eq!(spi.schedules(), None);
        spi.set_directory(directory(&[(1, "2/3", 4), (2, "7/1", 100)]));
        assert_eq!(spi.schedules(), Some(1));
        spi.add_object(raw(1, "2/3", b"\x89PNG"));
        let received = |spi: &Spi| -> Vec<_> {
            let objects = spi.objects.iter();
            objects.map(|(id, o)| (*id, o.body.is_some())).collect()
        };
        assert_eq!(received(&spi), [(1, true), (2, false)]);
        assert!(spi.objects[&1].problem.is_none());
        // a new version: what was received and is still part of it stays
        spi.set_directory(directory(&[(1, "2/3", 4), (3, "2/3", 9)]));
        assert_eq!(received(&spi), [(1, true), (3, false)]);
    }

    #[test]
    fn finds_invalid_objects() {
        let problem = |content_type, announced, body: &[u8]| {
            let mut spi = Spi::default();
            spi.set_directory(directory(&[(1, content_type, announced)]));
            spi.add_object(raw(1, content_type, body));
            let problem = spi.objects.remove(&1).unwrap().problem;
            problem.map(|p| (p.text, p.invalid))
        };
        let invalid = |text: &str| Some((text.to_owned(), true));
        assert_eq!(problem("2/3", 6, b"<html>"), invalid("not an image"));
        let size = problem("2/3", 5, b"\x89PNG");
        assert_eq!(size, invalid("4 bytes, but 5 announced"));
        let jpeg = problem("2/3", 3, b"\xff\xd8\xff").unwrap();
        assert_eq!(jpeg, ("announced as png, but is jpeg".into(), false));
        assert!(problem("7/0", 1, b"\x03").unwrap().0.contains("decoded"));
        // service information without a schedule
        assert_eq!(problem("7/1", 2, b"\x02\x00"), invalid("has no schedule"));
        assert_eq!(problem("7/0", 3, b"\x1f\x8b\x08"), None);
    }

    #[test]
    fn finds_the_programmes_of_a_service_once_and_in_order() {
        let mut spi = Spi::default();
        let start = 1_800_000_000;
        let later = [(start + 3600, 1800, "News"), (start + 5400, 600, "Weather")];
        let pi = schedule(0x4f01, &later);
        spi.programme_information.insert(("b".into(), 2), pi);
        let pi = schedule(0x4f01, &[(start, 3600, "Morning"), later[0]]);
        spi.programme_information.insert(("a".into(), 1), pi);
        let pi = schedule(0x4f02, &[(start, 60, "Other")]);
        spi.programme_information.insert(("c".into(), 1), pi);

        let keys: Vec<_> = spi.scheduled().into_iter().collect();
        assert_eq!(keys, [(0xe1, 0x4f01), (0xe1, 0x4f02)]);
        let programmes = spi.schedule(keys[0]);
        let names = programmes.iter().map(|b| name(&b.programme.names));
        assert_eq!(names.collect::<Vec<_>>(), ["Morning", "News", "Weather"]);
        let on_air = |time| programmes.iter().position(|b| b.is_on_air(time));
        assert_eq!(on_air(start - 1), None);
        assert_eq!(on_air(start + 3600), Some(1));
        assert!(spi.schedule((0xe1, 0x4f03)).is_empty());
    }

    #[test]
    fn shows_content_as_text_and_hex() {
        let object = SpiObject::received(raw(1, "7/0", b"\x03\x00"), None);
        assert_eq!(object.text().unwrap()[0], "{");
        let object = SpiObject::received(raw(1, "2/3", b"<html>\n</html>\0\0\0"), None);
        assert_eq!(object.text().unwrap()[0], "<html>");
        let hex = object.hex();
        assert_eq!(hex.len(), 2);
        assert_eq!(
            hex[0],
            "000000  3c 68 74 6d 6c 3e 0a 3c  2f 68 74 6d 6c 3e 00 00  <html>.</html>.."
        );
        assert_eq!(hex[1].find('.'), hex[0].find('<'));
    }
}
