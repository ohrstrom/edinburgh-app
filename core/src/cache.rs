//! Logos and history between runs, in the cache directory of the user. Losing it does no harm:
//! whatever cannot be read is ignored.
//!
//! ```text
//! images/<md5>    logos and slides as received
//! logos.json      which logo belongs to which service
//! history.json    texts, and references to the slides
//! ```

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::{self, JoinHandle};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::history::{History, ServiceHistory, ServiceKey};
use crate::model::{Logo, Picture};

/// Directory for the cache of an application, as usual on the OS.
pub fn directory(name: &str) -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("", "", name)?;
    Some(dirs.cache_dir().to_owned())
}

#[derive(Serialize, Deserialize)]
struct LogoEntry {
    ecc: u8,
    sid: u32,
    mimetype: String,
    md5: String,
}

pub(crate) struct Cache {
    directory: PathBuf,
    logos: Vec<LogoEntry>,
    /// Images that are written or were found.
    images: HashSet<String>,
    // files are written by a thread of its own
    writer: Option<Sender<(PathBuf, Vec<u8>)>>,
    thread: Option<JoinHandle<()>>,
}

impl Cache {
    /// Open the cache, returns what is stored. Removes images that are not needed any more.
    pub fn open(directory: PathBuf, now: i64) -> io::Result<(Self, History, Vec<Logo>)> {
        let images_directory = directory.join("images");
        fs::create_dir_all(&images_directory)?;

        let list: Vec<(ServiceKey, ServiceHistory)> = read_json(&directory.join("history.json"));
        let mut history = History::from_list(list, now);
        history.images = Some(images_directory.clone());

        let mut entries: Vec<LogoEntry> = read_json(&directory.join("logos.json"));
        let mut logos = Vec::new();
        entries.retain(|entry| {
            let Some(data) = read_image(&images_directory, &entry.md5) else {
                return false;
            };
            let picture = Picture::new(entry.md5.clone(), entry.mimetype.clone(), &data);
            logos.push(Logo::cached(entry.sid, entry.ecc, picture));
            true
        });

        let needed: HashSet<&str> = history
            .md5s()
            .chain(entries.iter().map(|e| e.md5.as_str()))
            .collect();
        let mut images = HashSet::new();
        for file in fs::read_dir(&images_directory)?.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if needed.contains(name.as_str()) {
                images.insert(name);
            } else if is_md5(name.trim_end_matches(".tmp")) {
                let _ = fs::remove_file(file.path());
            }
        }

        let (writer, files) = channel::<(PathBuf, Vec<u8>)>();
        let thread = thread::Builder::new().name("cache".into()).spawn(move || {
            for (path, data) in files {
                if let Err(error) = write(&path, &data) {
                    tracing::warn!("Cache: {}: {error}", path.display());
                }
            }
        })?;
        let cache = Self {
            directory,
            logos: entries,
            images,
            writer: Some(writer),
            thread: Some(thread),
        };
        Ok((cache, history, logos))
    }

    fn write(&self, name: &str, data: Vec<u8>) {
        if let Some(writer) = &self.writer {
            let _ = writer.send((self.directory.join(name), data));
        }
    }

    fn write_json(&self, name: &str, value: &impl Serialize) {
        match serde_json::to_vec(value) {
            Ok(data) => self.write(name, data),
            Err(error) => tracing::warn!("Cache: {name}: {error}"),
        }
    }

    pub fn add_image(&mut self, md5: &str, data: &[u8]) {
        if is_md5(md5) && self.images.insert(md5.to_owned()) {
            self.write(&format!("images/{md5}"), data.to_vec());
        }
    }

    /// Remember the logo used for a service.
    pub fn set_logo(&mut self, logo: &Logo, data: &[u8]) {
        let md5 = &logo.picture.md5;
        let known = self
            .logos
            .iter()
            .position(|l| (l.ecc, l.sid) == (logo.ecc, logo.sid));
        if known.is_some_and(|n| self.logos[n].md5 == *md5) {
            return;
        }
        self.add_image(md5, data);
        let entry = LogoEntry {
            ecc: logo.ecc,
            sid: logo.sid,
            mimetype: logo.picture.mimetype.clone(),
            md5: md5.clone(),
        };
        match known {
            Some(n) => self.logos[n] = entry,
            None => self.logos.push(entry),
        }
        self.write_json("logos.json", &self.logos);
    }

    pub fn save(&self, history: &mut History) {
        if std::mem::take(&mut history.changed) {
            self.write_json("history.json", &history.to_list());
        }
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        // the thread ends after writing the remaining files
        self.writer = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The names of the image files. Anything else could point out of the directory.
fn is_md5(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn read_image(directory: &Path, md5: &str) -> Option<Vec<u8>> {
    is_md5(md5)
        .then(|| fs::read(directory.join(md5)).ok())
        .flatten()
}

fn read_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(data) = fs::read(path) else {
        return T::default();
    };
    serde_json::from_slice(&data).unwrap_or_else(|error| {
        tracing::warn!("Cache: {}: {error}", path.display());
        T::default()
    })
}

/// Never leaves a partly written file behind.
fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, data)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{Seen, Slide};

    const KEY: ServiceKey = (0xe1, 0x4f01);
    const MD5: &str = "0123456789abcdef0123456789abcdef";
    const UNUSED: &str = "ffffffffffffffffffffffffffffffff";

    fn slide(md5: &str) -> Slide {
        Slide {
            seen: Seen::once(100),
            md5: md5.into(),
            mimetype: "image/png".into(),
            len: 3,
            dimensions: None,
            links: Vec::new(),
            data: None,
        }
    }

    #[test]
    fn keeps_history_and_logos_and_removes_unused_images() {
        let directory =
            std::env::temp_dir().join(format!("edinburgh-cache-{}", std::process::id()));
        let open = || Cache::open(directory.clone(), 200).unwrap();

        let (mut cache, mut history, logos) = open();
        assert!(logos.is_empty());
        history.add_slide(KEY, slide(MD5));
        cache.add_image(MD5, b"abc");
        cache.add_image(UNUSED, b"abc");
        cache.add_image("../outside", b"abc");
        let picture = Picture::new(MD5.into(), "image/png".into(), b"abc");
        cache.set_logo(&Logo::cached(KEY.1, KEY.0, picture), b"abc");
        cache.save(&mut history);
        drop(cache);

        let (_cache, history, logos) = open();
        assert_eq!(history.service(KEY).unwrap().slides[0], slide(MD5));
        assert_eq!((logos.len(), logos[0].picture.md5.as_str()), (1, MD5));
        let images = directory.join("images");
        assert_eq!(read_image(&images, MD5).unwrap(), b"abc");
        assert!(read_image(&images, UNUSED).is_none());
        assert_eq!(fs::read_dir(&images).unwrap().count(), 1);
        assert!(!directory.join("outside").exists());

        // damaged files are the same as none
        fs::write(directory.join("history.json"), b"{").unwrap();
        fs::write(directory.join("logos.json"), b"").unwrap();
        let (_cache, history, logos) = open();
        assert!(history.service(KEY).is_none() && logos.is_empty());
        fs::remove_dir_all(directory).unwrap();
    }
}
