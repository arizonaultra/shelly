//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod calc;
pub mod codes;
pub mod config;
pub mod convert;
pub mod date;
pub mod edit;
pub mod feeds;
pub mod files;
pub mod groups;
pub mod i18n;
pub mod ics;
pub mod journal;
pub mod layout;
pub mod query;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod ring;
pub mod search;
pub mod series;
pub mod sides;
pub mod sorting;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod treemap;
pub mod usage;
pub mod zones;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Shelly";
