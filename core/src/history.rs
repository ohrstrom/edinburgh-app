//! Dynamic labels and slides received earlier, by service.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use dablib::dab::pad::dl::DlObject;

use crate::cache;
use crate::model::{Pixels, Sls, decode_image};

const MAX_TEXTS: usize = 200;
const MAX_SLIDES: usize = 50;
/// Content seen again within this time belongs to the same entry: many services alternate between
/// a few texts or slides.
const SAME_ENTRY_SECS: i64 = 10 * 60;
const MAX_AGE_SECS: i64 = 7 * 24 * 60 * 60;

/// ECC (0: not known yet) and SId
pub type ServiceKey = (u8, u32);

/// Unix time, and how often it was seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub first: i64,
    pub last: i64,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub seen: Seen,
    pub text: String,
    /// DL+ content type and value
    pub tags: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub seen: Seen,
    pub md5: String,
    pub mimetype: String,
    pub len: usize,
    pub dimensions: Option<String>,
    pub links: Vec<String>,
    /// As received. Not set for slides of an earlier run, they are read from the cache.
    #[serde(skip)]
    pub data: Option<Arc<Vec<u8>>>,
}

impl Text {
    /// As received now.
    pub(crate) fn new(dl: &DlObject) -> Self {
        let tags = dl.get_dl_plus();
        let tags = tags.into_iter().map(|t| (t.kind.to_string(), t.value));
        Self {
            seen: Seen::once(chrono::Utc::now().timestamp()),
            text: dl.decode_label(),
            tags: tags.collect(),
        }
    }
}

impl Slide {
    /// As received now. Without `data` it is read from the cache.
    pub(crate) fn new(sls: &Sls, data: Option<Arc<Vec<u8>>>) -> Self {
        let links = [&sls.click_through_url, &sls.alternative_location_url];
        Self {
            seen: Seen::once(chrono::Utc::now().timestamp()),
            md5: sls.picture.md5.clone(),
            mimetype: sls.picture.mimetype.clone(),
            len: sls.picture.len,
            dimensions: sls.picture.dimensions(),
            links: links.into_iter().flatten().cloned().collect(),
            data,
        }
    }
}

/// Newest entries first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceHistory {
    pub texts: VecDeque<Text>,
    pub slides: VecDeque<Slide>,
}

trait Entry {
    fn seen(&self) -> &Seen;
    fn set_seen(&mut self, seen: Seen);
    fn is_same(&self, other: &Self) -> bool;
}

impl Entry for Text {
    fn seen(&self) -> &Seen {
        &self.seen
    }
    fn set_seen(&mut self, seen: Seen) {
        self.seen = seen;
    }
    fn is_same(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Entry for Slide {
    fn seen(&self) -> &Seen {
        &self.seen
    }
    fn set_seen(&mut self, seen: Seen) {
        self.seen = seen;
    }
    fn is_same(&self, other: &Self) -> bool {
        self.md5 == other.md5
    }
}

fn record<T: Entry>(entries: &mut VecDeque<T>, mut entry: T, max: usize) {
    let now = entry.seen().last;
    let known = entries
        .iter_mut()
        .find(|e| e.is_same(&entry) && now - e.seen().last <= SAME_ENTRY_SECS);
    if let Some(known) = known {
        let seen = known.seen();
        entry.set_seen(Seen {
            first: seen.first,
            last: now,
            count: seen.count + entry.seen().count,
        });
        // also takes over DL+ tags that came later
        *known = entry;
        return;
    }
    entries.push_front(entry);
    entries.truncate(max);
}

impl Seen {
    pub fn once(now: i64) -> Self {
        Self {
            first: now,
            last: now,
            count: 1,
        }
    }
}

#[derive(Default)]
pub struct History {
    services: HashMap<ServiceKey, ServiceHistory>,
    /// Changed since it was saved.
    pub(crate) changed: bool,
    /// Where images of earlier runs are.
    pub(crate) images: Option<PathBuf>,
}

impl History {
    pub fn service(&self, key: ServiceKey) -> Option<&ServiceHistory> {
        self.services.get(&key)
    }

    pub(crate) fn add_text(&mut self, key: ServiceKey, text: Text) {
        self.changed = true;
        let service = self.services.entry(key).or_default();
        record(&mut service.texts, text, MAX_TEXTS);
    }

    pub(crate) fn add_slide(&mut self, key: ServiceKey, slide: Slide) {
        self.changed = true;
        let service = self.services.entry(key).or_default();
        record(&mut service.slides, slide, MAX_SLIDES);
    }

    pub(crate) fn clear(&mut self, key: ServiceKey) {
        self.changed |= self.services.remove(&key).is_some();
    }

    /// The ECC became known: move what was recorded without it.
    pub(crate) fn set_ecc(&mut self, ecc: u8, sid: u32) {
        let Some(early) = self.services.remove(&(0, sid)) else {
            return;
        };
        // oldest first
        for text in early.texts.into_iter().rev() {
            self.add_text((ecc, sid), text);
        }
        for slide in early.slides.into_iter().rev() {
            self.add_slide((ecc, sid), slide);
        }
    }

    /// Decode a slide for display.
    pub fn pixels(&self, slide: &Slide) -> Option<Pixels> {
        let data = match &slide.data {
            Some(data) => Arc::clone(data),
            None => Arc::new(cache::read_image(self.images.as_ref()?, &slide.md5)?),
        };
        decode_image(&data).ok()
    }

    pub(crate) fn md5s(&self) -> impl Iterator<Item = &str> {
        let slides = self.services.values().flat_map(|s| &s.slides);
        slides.map(|s| s.md5.as_str())
    }

    pub(crate) fn to_list(&self) -> Vec<(&ServiceKey, &ServiceHistory)> {
        self.services.iter().collect()
    }

    pub(crate) fn from_list(list: Vec<(ServiceKey, ServiceHistory)>, now: i64) -> Self {
        let mut services: HashMap<_, _> = list.into_iter().collect();
        services.retain(|_, s| {
            s.texts.retain(|t| now - t.seen.last <= MAX_AGE_SECS);
            s.slides.retain(|t| now - t.seen.last <= MAX_AGE_SECS);
            !s.texts.is_empty() || !s.slides.is_empty()
        });
        Self {
            services,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: ServiceKey = (0xe1, 0x4f01);

    fn text(text: &str, now: i64) -> Text {
        Text {
            seen: Seen::once(now),
            text: text.into(),
            tags: Vec::new(),
        }
    }

    fn list(history: &History, key: ServiceKey) -> Vec<(String, i64, i64, u32)> {
        let texts = history.service(key).map(|s| s.texts.iter());
        texts
            .into_iter()
            .flatten()
            .map(|t| (t.text.clone(), t.seen.first, t.seen.last, t.seen.count))
            .collect()
    }

    #[test]
    fn counts_alternating_texts_and_starts_over_after_a_while() {
        let mut history = History::default();
        for (content, now) in [("A", 0), ("B", 10), ("A", 20), ("B", 30), ("A", 10_000)] {
            history.add_text(KEY, text(content, now));
        }
        assert_eq!(
            list(&history, KEY),
            [
                ("A".into(), 10_000, 10_000, 1),
                ("B".into(), 10, 30, 2),
                ("A".into(), 0, 20, 2),
            ]
        );
    }

    #[test]
    fn limits_the_number_and_age_of_entries() {
        let mut history = History::default();
        for n in 0..MAX_TEXTS as i64 + 5 {
            history.add_text(KEY, text(&n.to_string(), n));
        }
        let service = history.service(KEY).unwrap().clone();
        assert_eq!(service.texts.len(), MAX_TEXTS);
        assert_eq!(service.texts[0].text, "204");

        let loaded = History::from_list(vec![(KEY, service.clone())], MAX_AGE_SECS + 200);
        assert_eq!(loaded.service(KEY).unwrap().texts.len(), 5);
        let loaded = History::from_list(vec![(KEY, service)], MAX_AGE_SECS * 2);
        assert!(loaded.service(KEY).is_none());
    }

    #[test]
    fn moves_entries_when_the_ecc_is_known() {
        let mut history = History::default();
        history.add_text(KEY, text("old", 0));
        history.add_text((0, KEY.1), text("1", 10));
        history.add_text((0, KEY.1), text("2", 20));
        history.set_ecc(KEY.0, KEY.1);
        let texts: Vec<_> = list(&history, KEY).into_iter().map(|t| t.0).collect();
        assert_eq!(texts, ["2", "1", "old"]);
        assert!(history.service((0, KEY.1)).is_none());
    }
}
