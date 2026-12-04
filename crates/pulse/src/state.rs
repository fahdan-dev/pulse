//! Pure application state, independent of OS collectors and terminal backend.

use crate::config::{Config, SortColumn, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use pulse_core::model::{ProcessInfo, Snapshot};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const SETTINGS_ROWS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveModal {
    None,
    Help,
    Settings,
    ProcessDetail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    None,
    Quit,
    IntervalChanged(u64),
    ForceRefresh,
    SaveConfig,
}

#[derive(Debug, Clone)]
pub struct HistorySeries {
    pub cpu: VecDeque<u64>,
    pub memory: VecDeque<u64>,
    pub net_rx: VecDeque<u64>,
    pub net_tx: VecDeque<u64>,
    capacity: usize,
}

impl HistorySeries {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(10);
        Self {
            cpu: VecDeque::with_capacity(capacity),
            memory: VecDeque::with_capacity(capacity),
            net_rx: VecDeque::with_capacity(capacity),
            net_tx: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    pub fn push(&mut self, snapshot: &Snapshot) {
        Self::push_value(
            &mut self.cpu,
            self.capacity,
            snapshot.cpu.overall_usage.round().clamp(0.0, 100.0) as u64,
        );
        Self::push_value(
            &mut self.memory,
            self.capacity,
            snapshot.memory.usage_percent.round().clamp(0.0, 100.0) as u64,
        );
        Self::push_value(
            &mut self.net_rx,
            self.capacity,
            snapshot.network.rx_bytes_per_sec.max(0.0).round() as u64,
        );
        Self::push_value(
            &mut self.net_tx,
            self.capacity,
            snapshot.network.tx_bytes_per_sec.max(0.0).round() as u64,
        );
    }

    fn push_value(queue: &mut VecDeque<u64>, capacity: usize, value: u64) {
        if queue.len() >= capacity {
            queue.pop_front();
        }
        queue.push_back(value);
    }
}

pub struct AppState {
    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub snapshot: Snapshot,
    pub history: HistorySeries,
    pub sample_count: u64,
    pub sample_duration: Duration,
    pub paused: bool,
    pub filter: String,
    pub filter_editing: bool,
    pub selected_pid: Option<u32>,
    pub selected_row: usize,
    pub modal: ActiveModal,
    pub settings_row: usize,
    pub status_message: Option<(String, Instant)>,
    pub demo_mode: bool,
    pub process_table_rows: usize,
}

impl AppState {
    pub fn new(config: Config, config_path: Option<PathBuf>, demo_mode: bool) -> Self {
        let history_len = config.history_len;
        Self {
            config,
            config_path,
            snapshot: Snapshot::empty(),
            history: HistorySeries::new(history_len),
            sample_count: 0,
            sample_duration: Duration::ZERO,
            paused: false,
            filter: String::new(),
            filter_editing: false,
            selected_pid: None,
            selected_row: 0,
            modal: ActiveModal::None,
            settings_row: 0,
            status_message: None,
            demo_mode,
            process_table_rows: 12,
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    pub fn active_status(&self) -> Option<&str> {
        self.status_message.as_ref().and_then(|(msg, at)| {
            if at.elapsed() < Duration::from_secs(4) {
                Some(msg.as_str())
            } else {
                None
            }
        })
    }

    pub fn apply_snapshot(&mut self, snapshot: Snapshot, elapsed: Duration) {
        if self.paused {
            return;
        }
        self.snapshot = snapshot;
        self.sample_duration = elapsed;
        self.sample_count = self.sample_count.saturating_add(1);
        self.history.push(&self.snapshot);
        self.sync_selection();
    }

    pub fn visible_processes(&self) -> Vec<&ProcessInfo> {
        let needle = self.filter.trim().to_ascii_lowercase();
        let mut rows: Vec<&ProcessInfo> = self
            .snapshot
            .processes
            .processes
            .iter()
            .filter(|proc_info| {
                if needle.is_empty() {
                    return true;
                }
                proc_info.name.to_ascii_lowercase().contains(&needle)
                    || proc_info.pid.to_string().contains(&needle)
            })
            .collect();

        let desc = self.config.sort_desc;
        rows.sort_by(|a, b| {
            let ord = match self.config.sort_by {
                SortColumn::Cpu => a
                    .cpu_percent
                    .total_cmp(&b.cpu_percent)
                    .then_with(|| a.memory_bytes.cmp(&b.memory_bytes)),
                SortColumn::Memory => a
                    .memory_bytes
                    .cmp(&b.memory_bytes)
                    .then_with(|| a.cpu_percent.total_cmp(&b.cpu_percent)),
                SortColumn::Pid => a.pid.cmp(&b.pid),
                SortColumn::Name => a
                    .name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
                    .then_with(|| a.pid.cmp(&b.pid)),
                SortColumn::Threads => a
                    .threads
                    .cmp(&b.threads)
                    .then_with(|| a.cpu_percent.total_cmp(&b.cpu_percent)),
                SortColumn::Time => a
                    .cpu_time_secs
                    .total_cmp(&b.cpu_time_secs)
                    .then_with(|| a.pid.cmp(&b.pid)),
            };
            let ordered = if desc { ord.reverse() } else { ord };
            ordered.then_with(|| a.pid.cmp(&b.pid))
        });

        rows
    }

    pub fn selected_process(&self) -> Option<&ProcessInfo> {
        let visible = self.visible_processes();
        if let Some(pid) = self.selected_pid {
            if let Some(found) = visible.iter().copied().find(|p| p.pid == pid) {
                return Some(found);
            }
        }
        visible.get(self.selected_row).copied()
    }

    /// Keep selection anchored to the same PID when sorting shifts rows.
    pub fn sync_selection(&mut self) {
        let (row, pid) = {
            let visible = self.visible_processes();
            if visible.is_empty() {
                (0, None)
            } else if let Some(pid) = self.selected_pid {
                if let Some(idx) = visible.iter().position(|p| p.pid == pid) {
                    (idx, Some(pid))
                } else {
                    let clamped = self.selected_row.min(visible.len() - 1);
                    (clamped, Some(visible[clamped].pid))
                }
            } else {
                let clamped = self.selected_row.min(visible.len() - 1);
                (clamped, Some(visible[clamped].pid))
            }
        };
        self.selected_row = row;
        self.selected_pid = pid;
    }

    fn move_selection(&mut self, delta: isize) {
        let (row, pid) = {
            let visible = self.visible_processes();
            if visible.is_empty() {
                (0, None)
            } else {
                let max_idx = visible.len() - 1;
                let next = (self.selected_row as isize + delta).clamp(0, max_idx as isize) as usize;
                (next, Some(visible[next].pid))
            }
        };
        self.selected_row = row;
        self.selected_pid = pid;
    }

    fn jump_selection(&mut self, idx: usize) {
        let (row, pid) = {
            let visible = self.visible_processes();
            if visible.is_empty() {
                (0, None)
            } else {
                let next = idx.min(visible.len() - 1);
                (next, Some(visible[next].pid))
            }
        };
        self.selected_row = row;
        self.selected_pid = pid;
    }

    fn set_sort(&mut self, col: SortColumn) {
        if self.config.sort_by == col {
            self.config.sort_desc = !self.config.sort_desc;
        } else {
            self.config.sort_by = col;
            self.config.sort_desc = !matches!(col, SortColumn::Pid | SortColumn::Name);
        }
        self.sync_selection();
    }

    fn adjust_interval(&mut self, delta_ms: i64) -> AppAction {
        let next = (self.config.interval_ms as i64 + delta_ms)
            .clamp(MIN_INTERVAL_MS as i64, MAX_INTERVAL_MS as i64) as u64;
        if next != self.config.interval_ms {
            self.config.interval_ms = next;
            self.set_status(format!("Poll interval: {} ms", next));
            AppAction::IntervalChanged(next)
        } else {
            AppAction::None
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppAction {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
        {
            return AppAction::Quit;
        }

        if self.filter_editing {
            return self.handle_filter_key(key);
        }

        match self.modal {
            ActiveModal::Help => {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('?') | KeyCode::F(1) | KeyCode::Char('q') => {
                        self.modal = ActiveModal::None;
                    }
                    _ => {}
                }
                return AppAction::None;
            }
            ActiveModal::ProcessDetail => {
                match key.code {
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char('i') | KeyCode::Char('q') => {
                        self.modal = ActiveModal::None;
                    }
                    KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
                    KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
                    _ => {}
                }
                return AppAction::None;
            }
            ActiveModal::Settings => {
                return self.handle_settings_key(key);
            }
            ActiveModal::None => {}
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => AppAction::Quit,
            KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.sync_selection();
                    self.set_status("Cleared process filter");
                }
                AppAction::None
            }
            KeyCode::Char('?') | KeyCode::F(1) => {
                self.modal = ActiveModal::Help;
                AppAction::None
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                self.modal = ActiveModal::Settings;
                AppAction::None
            }
            KeyCode::Char(' ') => {
                self.paused = !self.paused;
                self.set_status(if self.paused {
                    "Sampling paused"
                } else {
                    "Sampling resumed"
                });
                if !self.paused {
                    AppAction::ForceRefresh
                } else {
                    AppAction::None
                }
            }
            KeyCode::Char('/') => {
                self.filter_editing = true;
                AppAction::None
            }
            KeyCode::Enter | KeyCode::Char('i') => {
                if self.selected_process().is_some() {
                    self.modal = ActiveModal::ProcessDetail;
                }
                AppAction::None
            }
            KeyCode::Char('v') | KeyCode::Char('V') => {
                self.config.core_view = self.config.core_view.toggle();
                self.set_status(format!("CPU view: {}", self.config.core_view.label()));
                AppAction::None
            }
            KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Char('1') => {
                self.set_sort(SortColumn::Cpu);
                AppAction::None
            }
            KeyCode::Char('m') | KeyCode::Char('M') | KeyCode::Char('2') => {
                self.set_sort(SortColumn::Memory);
                AppAction::None
            }
            KeyCode::Char('p') | KeyCode::Char('P') | KeyCode::Char('3') => {
                self.set_sort(SortColumn::Pid);
                AppAction::None
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Char('4') => {
                self.set_sort(SortColumn::Name);
                AppAction::None
            }
            KeyCode::Char('t') | KeyCode::Char('5') => {
                self.set_sort(SortColumn::Threads);
                AppAction::None
            }
            KeyCode::Char('T') | KeyCode::Char('u') | KeyCode::Char('6') => {
                self.set_sort(SortColumn::Time);
                AppAction::None
            }
            KeyCode::Tab => {
                let next = self.config.sort_by.next();
                self.set_sort(next);
                AppAction::None
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                self.config.sort_desc = !self.config.sort_desc;
                self.sync_selection();
                AppAction::None
            }
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char(']') => {
                self.adjust_interval(250)
            }
            KeyCode::Char('-') | KeyCode::Char('_') | KeyCode::Char('[') => {
                self.adjust_interval(-250)
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_selection(1);
                AppAction::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_selection(-1);
                AppAction::None
            }
            KeyCode::PageDown => {
                let step = self.process_table_rows.saturating_sub(2).max(5) as isize;
                self.move_selection(step);
                AppAction::None
            }
            KeyCode::PageUp => {
                let step = self.process_table_rows.saturating_sub(2).max(5) as isize;
                self.move_selection(-step);
                AppAction::None
            }
            KeyCode::Home | KeyCode::Char('g') => {
                self.jump_selection(0);
                AppAction::None
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.jump_selection(usize::MAX);
                AppAction::None
            }
            KeyCode::F(5) => AppAction::ForceRefresh,
            _ => AppAction::None,
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Enter => {
                self.filter_editing = false;
                self.sync_selection();
            }
            KeyCode::Esc => {
                self.filter_editing = false;
                self.filter.clear();
                self.sync_selection();
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.sync_selection();
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.push(ch);
                self.sync_selection();
            }
            _ => {}
        }
        AppAction::None
    }

    fn handle_settings_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Esc | KeyCode::Char('s') | KeyCode::Char('q') => {
                self.modal = ActiveModal::None;
                AppAction::None
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.settings_row = (self.settings_row + 1) % SETTINGS_ROWS;
                AppAction::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.settings_row = (self.settings_row + SETTINGS_ROWS - 1) % SETTINGS_ROWS;
                AppAction::None
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('-') => {
                self.step_setting(-1)
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('+') | KeyCode::Char('=') => {
                self.step_setting(1)
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if self.settings_row == SETTINGS_ROWS - 1 {
                    AppAction::SaveConfig
                } else {
                    self.step_setting(1)
                }
            }
            KeyCode::Char('w') => AppAction::SaveConfig,
            _ => AppAction::None,
        }
    }

    fn step_setting(&mut self, dir: i64) -> AppAction {
        match self.settings_row {
            0 => self.adjust_interval(dir * 250),
            1 => {
                self.config.sort_by = if dir >= 0 {
                    self.config.sort_by.next()
                } else {
                    // 5 steps forward == 1 step back in a 6-variant enum.
                    let mut col = self.config.sort_by;
                    for _ in 0..5 {
                        col = col.next();
                    }
                    col
                };
                self.sync_selection();
                AppAction::None
            }
            2 => {
                self.config.sort_desc = !self.config.sort_desc;
                self.sync_selection();
                AppAction::None
            }
            3 => {
                self.config.core_view = self.config.core_view.toggle();
                AppAction::None
            }
            4 => AppAction::SaveConfig,
            _ => AppAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::model::ProcessStats;

    fn sample_with_processes(procs: Vec<ProcessInfo>) -> Snapshot {
        let mut s = Snapshot::empty();
        s.cpu.overall_usage = 34.6;
        s.memory.total_bytes = 1000;
        s.memory.used_bytes = 600;
        s.memory.usage_percent = 60.0;
        s.network.rx_bytes_per_sec = 2048.0;
        s.network.tx_bytes_per_sec = 512.0;
        s.processes = ProcessStats {
            processes: procs,
            total_threads: 20,
        };
        s
    }

    #[test]
    fn sorts_and_filters_processes() {
        let mut state = AppState::new(Config::default(), None, true);
        let snap = sample_with_processes(vec![
            ProcessInfo {
                pid: 100,
                name: "alpha.exe".into(),
                cpu_percent: 5.0,
                memory_bytes: 500,
                ..ProcessInfo::default()
            },
            ProcessInfo {
                pid: 200,
                name: "beta.exe".into(),
                cpu_percent: 25.0,
                memory_bytes: 100,
                ..ProcessInfo::default()
            },
            ProcessInfo {
                pid: 300,
                name: "gamma.exe".into(),
                cpu_percent: 12.0,
                memory_bytes: 900,
                ..ProcessInfo::default()
            },
        ]);
        state.apply_snapshot(snap, Duration::from_millis(5));

        let visible = state.visible_processes();
        assert_eq!(
            visible.iter().map(|p| p.pid).collect::<Vec<_>>(),
            vec![200, 300, 100]
        );

        state.handle_key(KeyEvent::from(KeyCode::Char('m')));
        let by_mem = state.visible_processes();
        assert_eq!(
            by_mem.iter().map(|p| p.pid).collect::<Vec<_>>(),
            vec![300, 100, 200]
        );

        state.handle_key(KeyEvent::from(KeyCode::Char('/')));
        state.handle_key(KeyEvent::from(KeyCode::Char('b')));
        state.handle_key(KeyEvent::from(KeyCode::Char('e')));
        state.handle_key(KeyEvent::from(KeyCode::Enter));
        let filtered = state.visible_processes();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].pid, 200);
    }

    #[test]
    fn selection_stays_anchored_to_pid_across_resorts() {
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(
            sample_with_processes(vec![
                ProcessInfo {
                    pid: 10,
                    name: "one.exe".into(),
                    cpu_percent: 50.0,
                    memory_bytes: 100,
                    ..ProcessInfo::default()
                },
                ProcessInfo {
                    pid: 20,
                    name: "two.exe".into(),
                    cpu_percent: 10.0,
                    memory_bytes: 900,
                    ..ProcessInfo::default()
                },
            ]),
            Duration::from_millis(3),
        );

        state.handle_key(KeyEvent::from(KeyCode::Down));
        assert_eq!(state.selected_pid, Some(20));

        // Sort by memory: PID 20 moves to row 0 and should stay selected.
        state.handle_key(KeyEvent::from(KeyCode::Char('m')));
        assert_eq!(state.selected_pid, Some(20));
        assert_eq!(state.selected_row, 0);
    }

    #[test]
    fn interval_adjustments_clamp_and_emit_action() {
        let mut state = AppState::new(Config::default(), None, true);
        assert_eq!(
            state.handle_key(KeyEvent::from(KeyCode::Char('-'))),
            AppAction::IntervalChanged(750)
        );
        assert_eq!(state.config.interval_ms, 750);
        for _ in 0..10 {
            state.handle_key(KeyEvent::from(KeyCode::Char('-')));
        }
        assert_eq!(state.config.interval_ms, MIN_INTERVAL_MS);
    }

    #[test]
    fn paused_mode_ignores_incoming_snapshots() {
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(sample_with_processes(vec![]), Duration::from_millis(2));
        assert_eq!(state.sample_count, 1);

        state.handle_key(KeyEvent::from(KeyCode::Char(' ')));
        assert!(state.paused);
        state.apply_snapshot(sample_with_processes(vec![]), Duration::from_millis(2));
        assert_eq!(state.sample_count, 1);
    }
}
