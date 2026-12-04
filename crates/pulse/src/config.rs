//! Application settings and TOML persistence.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const MIN_INTERVAL_MS: u64 = 250;
pub const MAX_INTERVAL_MS: u64 = 10_000;
pub const DEFAULT_INTERVAL_MS: u64 = 1000;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortColumn {
    #[default]
    Cpu,
    Memory,
    Pid,
    Name,
    Threads,
    Time,
}

impl SortColumn {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU%",
            Self::Memory => "MEM",
            Self::Pid => "PID",
            Self::Name => "NAME",
            Self::Threads => "THR",
            Self::Time => "TIME",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Cpu => Self::Memory,
            Self::Memory => Self::Pid,
            Self::Pid => Self::Name,
            Self::Name => Self::Threads,
            Self::Threads => Self::Time,
            Self::Time => Self::Cpu,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cpu" => Some(Self::Cpu),
            "mem" | "memory" => Some(Self::Memory),
            "pid" => Some(Self::Pid),
            "name" => Some(Self::Name),
            "thr" | "threads" => Some(Self::Threads),
            "time" | "cputime" => Some(Self::Time),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreViewMode {
    #[default]
    Bars,
    Compact,
}

impl CoreViewMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Bars => Self::Compact,
            Self::Compact => Self::Bars,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "per-core bars",
            Self::Compact => "compact grid",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub interval_ms: u64,
    pub sort_by: SortColumn,
    pub sort_desc: bool,
    pub core_view: CoreViewMode,
    pub history_len: usize,
    pub top_processes_once: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INTERVAL_MS,
            sort_by: SortColumn::Cpu,
            sort_desc: true,
            core_view: CoreViewMode::Bars,
            history_len: 120,
            top_processes_once: 15,
        }
    }
}

impl Config {
    pub fn clamped(mut self) -> Self {
        self.interval_ms = self.interval_ms.clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS);
        self.history_len = self.history_len.clamp(30, 600);
        self.top_processes_once = self.top_processes_once.clamp(1, 200);
        self
    }

    pub fn default_path() -> Option<PathBuf> {
        if let Ok(app_data) = std::env::var("APPDATA") {
            if !app_data.is_empty() {
                return Some(PathBuf::from(app_data).join("pulse").join("config.toml"));
            }
        }
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("pulse").join("config.toml"));
            }
        }
        std::env::var("HOME")
            .ok()
            .filter(|home| !home.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("pulse")
                    .join("config.toml")
            })
    }

    pub fn load_from(path: &Path) -> Result<(Self, Option<String>), String> {
        if !path.exists() {
            return Ok((Self::default(), None));
        }
        let raw = fs::read_to_string(path)
            .map_err(|err| format!("failed to read config {}: {err}", path.display()))?;
        match toml::from_str::<Self>(&raw) {
            Ok(cfg) => Ok((cfg.clamped(), None)),
            Err(err) => Ok((
                Self::default(),
                Some(format!("invalid config {}: {err} (using defaults)", path.display())),
            )),
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                format!("failed to create config directory {}: {err}", parent.display())
            })?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|err| format!("failed to serialize config: {err}"))?;
        fs::write(path, body)
            .map_err(|err| format!("failed to write config {}: {err}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_extreme_values() {
        let cfg = Config {
            interval_ms: 10,
            history_len: 5,
            top_processes_once: 0,
            ..Config::default()
        }
        .clamped();
        assert_eq!(cfg.interval_ms, MIN_INTERVAL_MS);
        assert_eq!(cfg.history_len, 30);
        assert_eq!(cfg.top_processes_once, 1);
    }

    #[test]
    fn round_trips_toml() {
        let dir = std::env::temp_dir().join(format!("pulse_cfg_test_{}", std::process::id()));
        let path = dir.join("config.toml");
        let original = Config {
            interval_ms: 500,
            sort_by: SortColumn::Memory,
            sort_desc: false,
            core_view: CoreViewMode::Compact,
            history_len: 90,
            top_processes_once: 20,
        };
        original.save_to(&path).expect("save");
        let (loaded, warning) = Config::load_from(&path).expect("load");
        assert!(warning.is_none());
        assert_eq!(loaded, original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_toml_falls_back_gracefully() {
        let dir = std::env::temp_dir().join(format!("pulse_bad_cfg_{}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("config.toml");
        fs::write(&path, "interval_ms = [not a number").expect("write");
        let (loaded, warning) = Config::load_from(&path).expect("load");
        assert_eq!(loaded, Config::default());
        assert!(warning.is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
