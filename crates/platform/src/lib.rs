//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod agents;
pub mod answer;
pub mod apps;
pub mod audio;
pub mod bulk;
pub mod care;
pub mod chime;
pub mod clipboard;
pub mod disk;
pub mod edge;
pub mod files;
pub mod image;
pub mod inbox;
pub mod index;
pub mod keys;
pub mod knob;
pub mod media;
pub mod net;
pub mod notify;
pub mod ocr;
pub mod power;
pub mod privacy;
pub mod record;
pub mod renders;
pub mod sqlite;
pub mod stats;
pub mod stuck;
pub mod taskbar;
pub mod traces;
pub mod tray;
pub mod util;
pub mod wallpaper;
pub mod web;
pub mod wins;
pub mod zip;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
