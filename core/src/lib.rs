//! Everything the desktop GUIs have in common: connection, decoding, audio and the state shown.
//! Independent of the GUI toolkit.

pub mod analysis;
pub mod announcements;
mod audio;
pub mod backend;
pub mod cache;
pub mod capacity;
pub mod cli;
pub mod fic;
pub mod format;
mod framing;
pub mod history;
pub mod logs;
pub mod meter;
pub mod model;
pub mod pad;
pub mod recorder;
pub mod scan;
pub mod spi;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod timing;
pub mod update;
