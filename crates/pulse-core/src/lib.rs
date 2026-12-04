//! Platform-independent data models and the collector facade used by Pulse.
//!
//! Operating-system specific code lives in [`platform`]. Everything above that
//! layer (application state and the terminal UI) only ever sees [`model`] types.

pub mod collectors;
pub mod error;
pub mod format;
pub mod model;
pub mod platform;

pub use collectors::Collector;
pub use error::{CollectError, CollectorResult};
pub use model::Snapshot;
