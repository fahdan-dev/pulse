//! Operating-system specific collector implementations.
//!
//! The rest of the application only depends on the traits in
//! [`crate::collectors`], so adding a Linux backend means adding a module here
//! and extending the `cfg` below.

#[cfg(windows)]
mod windows;

use crate::collectors::Collector;
#[cfg(windows)]
use crate::error::CollectorResult;
#[cfg(not(windows))]
use crate::error::{CollectError, CollectorResult};

#[cfg(windows)]
pub fn create_collector() -> CollectorResult<Collector> {
    windows::create_collector()
}

#[cfg(windows)]
pub fn uptime_secs() -> CollectorResult<u64> {
    windows::uptime_secs()
}

#[cfg(not(windows))]
pub fn create_collector() -> CollectorResult<Collector> {
    Err(CollectError::Unsupported("system monitoring"))
}

#[cfg(not(windows))]
pub fn uptime_secs() -> CollectorResult<u64> {
    Ok(0)
}
