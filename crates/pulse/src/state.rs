//! Pure application state, independent of OS collectors and terminal backend.

use crate::config::{Config, SortColumn, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use pulse_core::model::{ProcessInfo, Snapshot};
use std::cmp::Ordering;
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

fn contains_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

fn compare_ascii_case_insensitive(left: &[u8], right: &[u8]) -> Ordering {
    for (a, b) in left.iter().zip(right.iter()) {
        let ord = a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
        if ord != Ordering::Equal {
            return ord;
        }
    }
    left.len().cmp(&right.len())
}

/// Write a PID's decimal digits into `buffer` and return the used suffix.
fn pid_digits(pid: u32, buffer: &mut [u8; 10]) -> &[u8] {
    let mut value = pid;
    let mut idx = buffer.len();
    loop {
        idx -= 1;
        buffer[idx] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    &buffer[idx..]
}

fn process_matches_filter(proc_info: &ProcessInfo, filter: &str) -> bool {
    let name = proc_info.name.as_bytes();
    let mut pid_buffer = [0u8; 10];
    let pid = pid_digits(proc_info.pid, &mut pid_buffer);
    for term in filter.split_ascii_whitespace() {
        let needle = term.as_bytes();
        if !contains_ascii_case_insensitive(name, needle)
            && !contains_ascii_case_insensitive(pid, needle)
        {
            return false;
        }
    }
    true
}

fn compare_processes(
    a: &ProcessInfo,
    b: &ProcessInfo,
    sort_by: SortColumn,
    desc: bool,
) -> Ordering {
    let ord = match sort_by {
        SortColumn::Cpu => a
            .cpu_percent
            .total_cmp(&b.cpu_percent)
            .then_with(|| a.memory_bytes.cmp(&b.memory_bytes)),
        SortColumn::Memory => a
            .memory_bytes
            .cmp(&b.memory_bytes)
            .then_with(|| a.cpu_percent.total_cmp(&b.cpu_percent)),
        SortColumn::Pid => a.pid.cmp(&b.pid),
        SortColumn::Name => compare_ascii_case_insensitive(a.name.as_bytes(), b.name.as_bytes())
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
        self.sort_processes();
        self.sample_duration = elapsed;
        self.sample_count = self.sample_count.saturating_add(1);
        self.history.push(&self.snapshot);
        self.sync_selection();
    }

    fn sort_processes(&mut self) {
        let sort_by = self.config.sort_by;
        let desc = self.config.sort_desc;
        self.snapshot
            .processes
            .processes
            .sort_unstable_by(|a, b| compare_processes(a, b, sort_by, desc));
    }

    pub fn visible_processes(&self) -> impl Iterator<Item = &ProcessInfo> + '_ {
        let filter = self.filter.as_str();
        self.snapshot
            .processes
            .processes
            .iter()
            .filter(move |proc_info| process_matches_filter(proc_info, filter))
    }

    pub fn selected_process(&self) -> Option<&ProcessInfo> {
        if let Some(pid) = self.selected_pid {
            if let Some(found) = self
                .visible_processes()
                .find(|proc_info| proc_info.pid == pid)
            {
                return Some(found);
            }
        }
        self.visible_processes().nth(self.selected_row)
    }

    /// Keep selection anchored to the same PID when sorting shifts rows.
    pub fn sync_selection(&mut self) {
        self.sync_selection_with_fallback(false);
    }

    fn sync_selection_after_filter_change(&mut self) {
        self.sync_selection_with_fallback(true);
    }

    fn sync_selection_with_fallback(&mut self, jump_to_first: bool) {
        let selected_pid = self.selected_pid;
        let preferred_row = self.selected_row;
        let mut matched = None;
        let mut first_pid = None;
        let mut last_pid = None;
        let mut preferred_pid = None;
        let mut count = 0usize;

        for (idx, proc_info) in self.visible_processes().enumerate() {
            if idx == 0 {
                first_pid = Some(proc_info.pid);
            }
            if Some(proc_info.pid) == selected_pid {
                matched = Some((idx, proc_info.pid));
                break;
            }
            if idx == preferred_row {
                preferred_pid = Some(proc_info.pid);
            }
            last_pid = Some(proc_info.pid);
            count += 1;
        }

        if let Some((row, pid)) = matched {
            self.selected_row = row;
            self.selected_pid = Some(pid);
        } else if count == 0 {
            self.selected_row = 0;
            self.selected_pid = None;
        } else if jump_to_first {
            self.selected_row = 0;
            self.selected_pid = first_pid;
        } else {
            let row = preferred_row.min(count - 1);
            let pid = if preferred_row < count {
                preferred_pid
            } else {
                last_pid
            };
            self.selected_row = row;
            self.selected_pid = pid;
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.visible_processes().count();
        if count == 0 {
            self.selected_row = 0;
            self.selected_pid = None;
            return;
        }
        let max_idx = count - 1;
        let next = (self.selected_row as isize + delta).clamp(0, max_idx as isize) as usize;
        let pid = self
            .visible_processes()
            .nth(next)
            .map(|proc_info| proc_info.pid);
        self.selected_row = next;
        self.selected_pid = pid;
    }

    fn jump_selection(&mut self, idx: usize) {
        let count = self.visible_processes().count();
        if count == 0 {
            self.selected_row = 0;
            self.selected_pid = None;
            return;
        }
        let next = idx.min(count - 1);
        let pid = self
            .visible_processes()
            .nth(next)
            .map(|proc_info| proc_info.pid);
        self.selected_row = next;
        self.selected_pid = pid;
    }

    fn set_sort(&mut self, col: SortColumn) {
        if self.config.sort_by == col {
            self.config.sort_desc = !self.config.sort_desc;
        } else {
            self.config.sort_by = col;
            self.config.sort_desc = !matches!(col, SortColumn::Pid | SortColumn::Name);
        }
        self.sort_processes();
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
                    self.sync_selection_after_filter_change();
                    self.set_status("Cleared process search");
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
                self.sort_processes();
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
                self.sync_selection_after_filter_change();
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.sync_selection_after_filter_change();
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.filter.push(ch);
                self.sync_selection_after_filter_change();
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
                self.sort_processes();
                self.sync_selection();
                AppAction::None
            }
            2 => {
                self.config.sort_desc = !self.config.sort_desc;
                self.sort_processes();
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
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    struct CountingAllocator;

    thread_local! {
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }

    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static GLOBAL: CountingAllocator = CountingAllocator;

    fn count_allocations<T>(f: impl FnOnce() -> T) -> (T, usize) {
        ALLOCATIONS.with(|count| count.set(0));
        let value = f();
        let allocations = ALLOCATIONS.with(|count| count.get());
        (value, allocations)
    }

    fn visible_pids(state: &AppState) -> Vec<u32> {
        state
            .visible_processes()
            .map(|proc_info| proc_info.pid)
            .collect()
    }

    fn process(pid: u32, name: &str, cpu_percent: f32, memory_bytes: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            name: name.into(),
            cpu_percent,
            memory_bytes,
            ..ProcessInfo::default()
        }
    }

    fn type_filter(state: &mut AppState, text: &str) {
        state.filter.clear();
        state.filter_editing = true;
        for ch in text.chars() {
            state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
        }
        state.handle_key(KeyEvent::from(KeyCode::Enter));
    }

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

        assert_eq!(visible_pids(&state), vec![200, 300, 100]);

        state.handle_key(KeyEvent::from(KeyCode::Char('m')));
        assert_eq!(visible_pids(&state), vec![300, 100, 200]);

        state.handle_key(KeyEvent::from(KeyCode::Char('/')));
        state.handle_key(KeyEvent::from(KeyCode::Char('b')));
        state.handle_key(KeyEvent::from(KeyCode::Char('e')));
        state.handle_key(KeyEvent::from(KeyCode::Enter));
        assert_eq!(visible_pids(&state), vec![200]);
    }

    #[test]
    fn filter_requires_all_whitespace_terms_to_match_name_or_pid() {
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(
            sample_with_processes(vec![
                process(14820, "rust-analyzer.exe", 40.0, 300),
                process(9312, "msedge.exe", 30.0, 500),
                process(4416, "Code.exe", 20.0, 200),
                process(9313, "Notepad.exe", 10.0, 100),
                process(0, "System Idle Process", 0.0, 0),
            ]),
            Duration::from_millis(4),
        );

        type_filter(&mut state, "EDGE    93");
        assert_eq!(visible_pids(&state), vec![9312]);

        type_filter(&mut state, "931");
        assert_eq!(visible_pids(&state), vec![9312, 9313]);

        type_filter(&mut state, "system 0");
        assert_eq!(visible_pids(&state), vec![0]);

        type_filter(&mut state, "msedge 4416");
        assert!(visible_pids(&state).is_empty());

        type_filter(&mut state, "CoDe");
        assert_eq!(visible_pids(&state), vec![4416]);

        type_filter(&mut state, "   ");
        assert_eq!(visible_pids(&state), vec![14820, 9312, 4416, 9313, 0]);
    }

    #[test]
    fn filter_change_jumps_to_first_match_when_selected_process_is_hidden() {
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(
            sample_with_processes(vec![
                process(100, "chrome-one.exe", 40.0, 100),
                process(200, "chrome-two.exe", 30.0, 100),
                process(300, "firefox.exe", 20.0, 100),
                process(400, "chrome-three.exe", 10.0, 100),
            ]),
            Duration::from_millis(4),
        );
        state.handle_key(KeyEvent::from(KeyCode::Down));
        state.handle_key(KeyEvent::from(KeyCode::Down));
        assert_eq!(state.selected_pid, Some(300));

        state.handle_key(KeyEvent::from(KeyCode::Char('/')));
        for ch in "chrome".chars() {
            state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
        }

        assert_eq!(state.selected_pid, Some(100));
        assert_eq!(state.selected_row, 0);
    }

    #[test]
    fn sorts_processes_in_place_and_by_name_case_insensitively() {
        let config = Config {
            sort_by: SortColumn::Name,
            sort_desc: false,
            ..Config::default()
        };
        let mut state = AppState::new(config, None, true);
        state.apply_snapshot(
            sample_with_processes(vec![
                process(1, "beta.exe", 10.0, 100),
                process(2, "Alpha.exe", 20.0, 200),
                process(3, "gamma.exe", 30.0, 300),
            ]),
            Duration::from_millis(4),
        );

        assert_eq!(visible_pids(&state), vec![2, 1, 3]);
        let stored: Vec<u32> = state
            .snapshot
            .processes
            .processes
            .iter()
            .map(|proc_info| proc_info.pid)
            .collect();
        assert_eq!(stored, vec![2, 1, 3]);

        state.handle_key(KeyEvent::from(KeyCode::Char('r')));
        assert_eq!(visible_pids(&state), vec![3, 1, 2]);
        let stored: Vec<u32> = state
            .snapshot
            .processes
            .processes
            .iter()
            .map(|proc_info| proc_info.pid)
            .collect();
        assert_eq!(stored, vec![3, 1, 2]);
    }

    #[test]
    fn filtering_and_selection_are_allocation_free() {
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(
            sample_with_processes(vec![
                process(14820, "rust-analyzer.exe", 40.0, 300),
                process(9312, "msedge.exe", 30.0, 500),
                process(4416, "Code.exe", 20.0, 200),
            ]),
            Duration::from_millis(4),
        );
        state.filter = "EDGE 93".to_string();
        state.sync_selection();

        let key_down = KeyEvent::from(KeyCode::Down);
        let key_up = KeyEvent::from(KeyCode::Up);
        let key_memory = KeyEvent::from(KeyCode::Char('m'));
        let key_reverse = KeyEvent::from(KeyCode::Char('r'));
        let (result, allocations) = count_allocations(|| {
            let visible_sum: usize = state
                .visible_processes()
                .map(|proc_info| proc_info.pid as usize)
                .sum();
            let selected = state
                .selected_process()
                .map(|proc_info| proc_info.pid as usize)
                .unwrap_or(0);
            let _ = state.handle_key(key_down);
            let _ = state.handle_key(key_up);
            visible_sum + selected
        });

        assert_eq!(result, 18_624);
        assert_eq!(allocations, 0);
        assert_eq!(state.selected_pid, Some(9312));

        let (_, sort_allocations) = count_allocations(|| {
            let _ = state.handle_key(key_memory);
            let _ = state.handle_key(key_reverse);
        });
        assert_eq!(sort_allocations, 0);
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
