//! Ratatui presentation layer. Reads only [`AppState`] and [`pulse_core::model`].

use crate::config::{CoreViewMode, SortColumn};
use crate::state::{ActiveModal, AppState};
use pulse_core::format;
use ratatui::layout::{Alignment, Constraint, Direction, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, Paragraph, RenderDirection, Row, Sparkline, Table,
    TableState, Wrap,
};
use ratatui::Frame;
use std::collections::VecDeque;

const BG_SELECTED: Color = Color::Rgb(30, 41, 59);
const BORDER_NORMAL: Color = Color::Rgb(51, 65, 85);
const BORDER_ACCENT: Color = Color::Rgb(56, 189, 248);
const TEXT_PRIMARY: Color = Color::Rgb(226, 232, 240);
const TEXT_MUTED: Color = Color::Rgb(148, 163, 184);
const ACCENT_CYAN: Color = Color::Rgb(56, 189, 248);
const ACCENT_EMERALD: Color = Color::Rgb(52, 211, 153);
const ACCENT_AMBER: Color = Color::Rgb(251, 191, 36);
const ACCENT_RED: Color = Color::Rgb(248, 113, 113);
const ACCENT_VIOLET: Color = Color::Rgb(167, 139, 250);

fn usage_color(pct: f32) -> Color {
    if pct >= 85.0 {
        ACCENT_RED
    } else if pct >= 60.0 {
        ACCENT_AMBER
    } else {
        ACCENT_EMERALD
    }
}

fn panel_block(title: Line<'_>) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_NORMAL))
        .title(title)
}

fn modal_block(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER_ACCENT))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ))
}

fn meter_bar(pct: f32, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let clamped = pct.clamp(0.0, 100.0) / 100.0;
    let filled = (clamped * width as f32).round() as usize;
    let filled = filled.min(width);
    let empty = width - filled;
    format!("{}{}", "█".repeat(filled), "░".repeat(empty))
}

fn rev_series(series: &VecDeque<u64>) -> Vec<u64> {
    series.iter().rev().copied().collect()
}

pub fn render(frame: &mut Frame<'_>, state: &mut AppState) {
    let area = frame.area();
    if area.width < 24 || area.height < 12 {
        let msg = Paragraph::new("Terminal too small for pulse (min 24x12)")
            .style(Style::default().fg(ACCENT_AMBER));
        frame.render_widget(msg, area);
        return;
    }

    let core_count = state.snapshot.cpu.per_core.len().max(1);
    let cpu_panel_width = (area.width / 2).saturating_sub(2);
    let core_cols = match state.config.core_view {
        CoreViewMode::Bars => {
            if cpu_panel_width >= 76 && core_count >= 4 {
                4
            } else if cpu_panel_width >= 38 && core_count >= 2 {
                2
            } else {
                1
            }
        }
        CoreViewMode::Compact => (cpu_panel_width / 10).max(1) as usize,
    };
    let core_rows = core_count.div_ceil(core_cols).min(6) as u16;
    let top_height = (6 + core_rows).min(area.height.saturating_sub(12)).max(7);

    let disk_rows = state.snapshot.disks.volumes.len().clamp(1, 3) as u16;
    let iface_rows = state.snapshot.network.interfaces.len().clamp(1, 2) as u16;
    let mid_height = (2 + disk_rows.max(iface_rows + 2)).min(8);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(top_height),
            Constraint::Length(mid_height),
            Constraint::Min(7),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, chunks[0], state);

    let top_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(chunks[1]);
    render_cpu(frame, top_cols[0], state, core_cols);
    render_memory(frame, top_cols[1], state);

    let mid_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[2]);
    render_disks(frame, mid_cols[0], state);
    render_network(frame, mid_cols[1], state);

    render_processes(frame, chunks[3], state);
    render_footer(frame, chunks[4], state);

    match state.modal {
        ActiveModal::None => {}
        ActiveModal::Help => render_help_modal(frame, area),
        ActiveModal::Settings => render_settings_modal(frame, area, state),
        ActiveModal::ProcessDetail => render_process_modal(frame, area, state),
    }
}

fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let sys = &state.snapshot.system;
    let host = if sys.hostname.is_empty() {
        "local".to_string()
    } else {
        sys.hostname.clone()
    };
    let os = if sys.os_name.is_empty() {
        "Windows".to_string()
    } else {
        sys.os_name.clone()
    };
    let cores = sys.logical_cores.max(state.snapshot.cpu.per_core.len());

    let mut left_spans = vec![
        Span::styled(
            " PULSE ",
            Style::default()
                .fg(Color::Rgb(15, 23, 42))
                .bg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            host,
            Style::default()
                .fg(TEXT_PRIMARY)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" · {os} · {cores} cores · up {}", format::uptime(sys.uptime_secs)),
            Style::default().fg(TEXT_MUTED),
        ),
    ];

    if state.demo_mode {
        left_spans.push(Span::styled(
            " · DEMO",
            Style::default()
                .fg(ACCENT_VIOLET)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let interval_str = if state.config.interval_ms % 1000 == 0 {
        format!("{}.0s", state.config.interval_ms / 1000)
    } else {
        format!("{}ms", state.config.interval_ms)
    };
    let latency_ms = state.sample_duration.as_secs_f64() * 1000.0;

    let mut right_spans = Vec::new();
    if !state.snapshot.warnings.is_empty() {
        right_spans.push(Span::styled(
            format!(" ! {} warn  ", state.snapshot.warnings.len()),
            Style::default().fg(ACCENT_AMBER),
        ));
    }
    right_spans.push(Span::styled(
        format!("{latency_ms:.1}ms  "),
        Style::default().fg(TEXT_MUTED),
    ));
    if state.paused {
        right_spans.push(Span::styled(
            " PAUSED ",
            Style::default()
                .fg(Color::Rgb(15, 23, 42))
                .bg(ACCENT_AMBER)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        right_spans.push(Span::styled(
            format!(" LIVE {interval_str} "),
            Style::default()
                .fg(Color::Rgb(15, 23, 42))
                .bg(ACCENT_EMERALD)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(20), Constraint::Length(28)])
        .split(area);

    frame.render_widget(Paragraph::new(Line::from(left_spans)), cols[0]);
    frame.render_widget(
        Paragraph::new(Line::from(right_spans)).alignment(ratatui::layout::Alignment::Right),
        cols[1],
    );
}

fn render_cpu(frame: &mut Frame<'_>, area: Rect, state: &AppState, core_cols: usize) {
    let cpu = &state.snapshot.cpu;
    let overall_color = usage_color(cpu.overall_usage);
    let title = Line::from(vec![
        Span::styled(
            " CPU ",
            Style::default()
                .fg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{} ", format::percent(cpu.overall_usage)),
            Style::default()
                .fg(overall_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    let block = panel_block(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 3 || inner.width < 12 {
        return;
    }

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Min(1),
        ])
        .split(inner);

    let breakdown = Line::from(vec![
        Span::styled("user ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            format!("{:>5}", format::percent(cpu.user_percent)),
            Style::default().fg(ACCENT_CYAN),
        ),
        Span::styled("  sys ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            format!("{:>5}", format::percent(cpu.system_percent)),
            Style::default().fg(ACCENT_AMBER),
        ),
        Span::styled("  idle ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            format!("{:>5}", format::percent(cpu.idle_percent)),
            Style::default().fg(TEXT_PRIMARY),
        ),
    ]);
    frame.render_widget(Paragraph::new(breakdown), sections[0]);

    let spark_data = rev_series(&state.history.cpu);
    let sparkline = Sparkline::default()
        .data(&spark_data)
        .max(100)
        .direction(RenderDirection::RightToLeft)
        .style(Style::default().fg(ACCENT_CYAN));
    frame.render_widget(sparkline, sections[1]);

    render_cores(frame, sections[2], &cpu.per_core, core_cols, state.config.core_view);
}

fn render_cores(
    frame: &mut Frame<'_>,
    area: Rect,
    per_core: &[f32],
    cols: usize,
    mode: CoreViewMode,
) {
    if area.height == 0 || per_core.is_empty() {
        return;
    }
    let cols = cols.max(1);
    let max_lines = area.height as usize;
    let cell_width = (area.width as usize) / cols;
    let mut lines = Vec::new();

    for (row_idx, chunk) in per_core.chunks(cols).enumerate() {
        if row_idx >= max_lines {
            break;
        }
        let mut spans = Vec::new();
        for (col_idx, &val) in chunk.iter().enumerate() {
            let core_id = row_idx * cols + col_idx;
            let color = usage_color(val);
            let pct_str = format!("{:>4}", format::percent(val));
            match mode {
                CoreViewMode::Bars => {
                    let bar_w = cell_width.saturating_sub(11).clamp(3, 18);
                    spans.push(Span::styled(
                        format!("C{core_id:02} "),
                        Style::default().fg(TEXT_MUTED),
                    ));
                    spans.push(Span::styled(
                        meter_bar(val, bar_w),
                        Style::default().fg(color),
                    ));
                    spans.push(Span::styled(
                        format!("{pct_str} "),
                        Style::default().fg(TEXT_PRIMARY),
                    ));
                }
                CoreViewMode::Compact => {
                    spans.push(Span::styled(
                        format!("{core_id:02}:"),
                        Style::default().fg(TEXT_MUTED),
                    ));
                    spans.push(Span::styled(
                        format!("{pct_str} "),
                        Style::default().fg(color),
                    ));
                }
            }
        }
        lines.push(Line::from(spans));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn render_memory(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let mem = &state.snapshot.memory;
    let color = usage_color(mem.usage_percent);
    let title = Line::from(vec![
        Span::styled(
            " Memory ",
            Style::default()
                .fg(ACCENT_VIOLET)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{} ", format::percent(mem.usage_percent)),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
    ]);
    let block = panel_block(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 4 || inner.width < 14 {
        return;
    }

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);

    let ram_label = Line::from(vec![
        Span::styled("RAM   ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            format!(
                "{} / {}",
                format::bytes(mem.used_bytes),
                format::bytes(mem.total_bytes)
            ),
            Style::default().fg(TEXT_PRIMARY),
        ),
        Span::styled(
            format!("  avail {}", format::bytes(mem.available_bytes)),
            Style::default().fg(TEXT_MUTED),
        ),
    ]);
    frame.render_widget(Paragraph::new(ram_label), sections[0]);

    let bar_width = (inner.width as usize).saturating_sub(6).max(8);
    let ram_bar = Line::from(vec![
        Span::styled(
            meter_bar(mem.usage_percent, bar_width),
            Style::default().fg(color),
        ),
        Span::styled(
            format!(" {:>4}", format::percent(mem.usage_percent)),
            Style::default()
                .fg(color)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(ram_bar), sections[1]);

    let spark_data = rev_series(&state.history.memory);
    let sparkline = Sparkline::default()
        .data(&spark_data)
        .max(100)
        .direction(RenderDirection::RightToLeft)
        .style(Style::default().fg(ACCENT_VIOLET));
    frame.render_widget(sparkline, sections[2]);

    let commit_label = Line::from(vec![
        Span::styled("Commit ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            format!(
                "{} / {}",
                format::bytes(mem.commit_used_bytes),
                format::bytes(mem.commit_total_bytes)
            ),
            Style::default().fg(TEXT_PRIMARY),
        ),
        Span::styled(
            format!("  swap {}", format::bytes(mem.swap_used_bytes)),
            Style::default().fg(TEXT_MUTED),
        ),
    ]);
    frame.render_widget(Paragraph::new(commit_label), sections[3]);

    let commit_color = usage_color(mem.commit_percent);
    let commit_bar = Line::from(vec![
        Span::styled(
            meter_bar(mem.commit_percent, bar_width),
            Style::default().fg(commit_color),
        ),
        Span::styled(
            format!(" {:>4}", format::percent(mem.commit_percent)),
            Style::default()
                .fg(commit_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(commit_bar), sections[4]);
}

fn render_disks(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let disks = &state.snapshot.disks;
    let title = Line::from(vec![
        Span::styled(
            " Disks ",
            Style::default()
                .fg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("({}) ", disks.volumes.len()),
            Style::default().fg(TEXT_MUTED),
        ),
    ]);
    let block = panel_block(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 12 {
        return;
    }

    if disks.volumes.is_empty() {
        frame.render_widget(
            Paragraph::new("No local volumes detected").style(Style::default().fg(TEXT_MUTED)),
            inner,
        );
        return;
    }

    let mut lines = Vec::new();
    let bar_w = if inner.width >= 54 { 12 } else { 6 };
    for vol in disks.volumes.iter().take(inner.height as usize) {
        let color = usage_color(vol.usage_percent);
        let tag = if !vol.label.is_empty() {
            format::truncate(&vol.label, 10)
        } else {
            vol.kind.map(|k| k.label()).unwrap_or("disk").to_string()
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<3} ", vol.mount),
                Style::default()
                    .fg(TEXT_PRIMARY)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("{tag:<10} "), Style::default().fg(TEXT_MUTED)),
            Span::styled(
                meter_bar(vol.usage_percent, bar_w),
                Style::default().fg(color),
            ),
            Span::styled(
                format!(" {:>4}  ", format::percent(vol.usage_percent)),
                Style::default().fg(color),
            ),
            Span::styled(
                format!(
                    "{}/{}",
                    format::bytes(vol.used_bytes),
                    format::bytes(vol.total_bytes)
                ),
                Style::default().fg(TEXT_MUTED),
            ),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_network(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let net = &state.snapshot.network;
    let title = Line::from(vec![
        Span::styled(
            " Network ",
            Style::default()
                .fg(ACCENT_EMERALD)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("({} up) ", net.interfaces.len()),
            Style::default().fg(TEXT_MUTED),
        ),
    ]);
    let block = panel_block(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 2 || inner.width < 14 {
        return;
    }

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(inner);

    let rates = Line::from(vec![
        Span::styled("▼ RX ", Style::default().fg(ACCENT_EMERALD)),
        Span::styled(
            format!("{:<11}", format::rate(net.rx_bytes_per_sec)),
            Style::default()
                .fg(TEXT_PRIMARY)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" ▲ TX ", Style::default().fg(ACCENT_CYAN)),
        Span::styled(
            format!("{:<11}", format::rate(net.tx_bytes_per_sec)),
            Style::default()
                .fg(TEXT_PRIMARY)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                " tot {}/{}",
                format::bytes(net.total_rx_bytes),
                format::bytes(net.total_tx_bytes)
            ),
            Style::default().fg(TEXT_MUTED),
        ),
    ]);
    frame.render_widget(Paragraph::new(rates), sections[0]);

    let spark_halves = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(sections[1]);

    let rx_split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(3), Constraint::Min(4)])
        .split(spark_halves[0]);
    frame.render_widget(
        Paragraph::new(Span::styled("rx ", Style::default().fg(ACCENT_EMERALD))),
        rx_split[0],
    );
    let rx_data = rev_series(&state.history.net_rx);
    let rx_max = rx_data.iter().copied().max().unwrap_or(1024).max(1024);
    let rx_spark = Sparkline::default()
        .data(&rx_data)
        .max(rx_max)
        .direction(RenderDirection::RightToLeft)
        .style(Style::default().fg(ACCENT_EMERALD));
    frame.render_widget(rx_spark, rx_split[1]);

    let tx_split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(4)])
        .split(spark_halves[1]);
    frame.render_widget(
        Paragraph::new(Span::styled(" tx ", Style::default().fg(ACCENT_CYAN))),
        tx_split[0],
    );
    let tx_data = rev_series(&state.history.net_tx);
    let tx_max = tx_data.iter().copied().max().unwrap_or(1024).max(1024);
    let tx_spark = Sparkline::default()
        .data(&tx_data)
        .max(tx_max)
        .direction(RenderDirection::RightToLeft)
        .style(Style::default().fg(ACCENT_CYAN));
    frame.render_widget(tx_spark, tx_split[1]);

    let mut iface_lines = Vec::new();
    if net.interfaces.is_empty() {
        iface_lines.push(Line::from(Span::styled(
            "No active network interfaces",
            Style::default().fg(TEXT_MUTED),
        )));
    } else {
        let desc_max = (sections[2].width as usize).saturating_sub(26).max(8);
        for iface in net
            .interfaces
            .iter()
            .take(sections[2].height as usize)
        {
            iface_lines.push(Line::from(vec![
                Span::styled(
                    format!("{:<12} ", format::truncate(&iface.name, 12)),
                    Style::default().fg(TEXT_PRIMARY),
                ),
                Span::styled(
                    format!("{:<10} ", format::bitrate(iface.link_speed_bps)),
                    Style::default().fg(ACCENT_EMERALD),
                ),
                Span::styled(
                    format::truncate(&iface.description, desc_max),
                    Style::default().fg(TEXT_MUTED),
                ),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(iface_lines), sections[2]);
}

fn render_processes(frame: &mut Frame<'_>, area: Rect, state: &mut AppState) {
    let total_count = state.snapshot.processes.processes.len();
    let total_threads = state.snapshot.processes.total_threads;
    let filter_active = !state.filter.is_empty();
    let shown_count = state.visible_processes().count();

    let mut title_spans = vec![
        Span::styled(
            " Processes ",
            Style::default()
                .fg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            if filter_active {
                format!("({shown_count}/{total_count} · {total_threads} thr) ")
            } else {
                format!("({total_count} · {total_threads} thr) ")
            },
            Style::default().fg(TEXT_MUTED),
        ),
        Span::styled(
            format!(
                "· sort: {} {} ",
                state.config.sort_by.label(),
                if state.config.sort_desc { "▼" } else { "▲" }
            ),
            Style::default().fg(ACCENT_AMBER),
        ),
    ];

    if state.filter_editing || filter_active {
        let cursor = if state.filter_editing { "_" } else { "" };
        title_spans.push(Span::styled(
            format!("· search: \"{}{}\" ", state.filter, cursor),
            Style::default().fg(ACCENT_EMERALD),
        ));
    }

    let block = panel_block(Line::from(title_spans));
    let inner = block.inner(area);
    state.process_table_rows = inner.height.saturating_sub(1) as usize;

    let arrow = if state.config.sort_desc { "▼" } else { "▲" };
    let header_cell = |col: SortColumn, label: &str| {
        if state.config.sort_by == col {
            Cell::from(format!("{label} {arrow}")).style(
                Style::default()
                    .fg(ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Cell::from(label.to_string()).style(
                Style::default()
                    .fg(TEXT_MUTED)
                    .add_modifier(Modifier::BOLD),
            )
        }
    };

    let header = Row::new([
        header_cell(SortColumn::Pid, "PID"),
        header_cell(SortColumn::Name, "NAME"),
        header_cell(SortColumn::Cpu, "CPU%"),
        header_cell(SortColumn::Memory, "MEMORY"),
        Cell::from("MEM%").style(
            Style::default()
                .fg(TEXT_MUTED)
                .add_modifier(Modifier::BOLD),
        ),
        header_cell(SortColumn::Threads, "THR"),
        header_cell(SortColumn::Time, "TIME"),
    ])
    .height(1);

    let name_width = (inner.width as usize).saturating_sub(55).max(12);
    let selected_row = state.selected_row;
    let rows = state.visible_processes().map(|proc_info| {
        let cpu_color = if proc_info.cpu_percent >= 25.0 {
            ACCENT_RED
        } else if proc_info.cpu_percent >= 5.0 {
            ACCENT_AMBER
        } else {
            TEXT_PRIMARY
        };
        Row::new([
            Cell::from(format!("{:>6}", proc_info.pid)).style(Style::default().fg(TEXT_MUTED)),
            Cell::from(format::truncate(&proc_info.name, name_width))
                .style(Style::default().fg(TEXT_PRIMARY)),
            Cell::from(format!("{:>6}", format::percent(proc_info.cpu_percent)))
                .style(Style::default().fg(cpu_color)),
            Cell::from(format!("{:>10}", format::bytes(proc_info.memory_bytes)))
                .style(Style::default().fg(TEXT_PRIMARY)),
            Cell::from(format!("{:>6}", format::percent(proc_info.memory_percent)))
                .style(Style::default().fg(TEXT_MUTED)),
            Cell::from(format!("{:>5}", proc_info.threads))
                .style(Style::default().fg(TEXT_MUTED)),
            Cell::from(format!("{:>8}", format::uptime(proc_info.cpu_time_secs as u64)))
                .style(Style::default().fg(TEXT_MUTED)),
        ])
    });

    let widths = [
        Constraint::Length(7),
        Constraint::Min(14),
        Constraint::Length(7),
        Constraint::Length(11),
        Constraint::Length(7),
        Constraint::Length(6),
        Constraint::Length(9),
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(block)
        .row_highlight_style(
            Style::default()
                .bg(BG_SELECTED)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut table_state = TableState::default();
    if shown_count > 0 {
        table_state.select(Some(selected_row.min(shown_count - 1)));
    }
    frame.render_stateful_widget(table, area, &mut table_state);

    if shown_count == 0 {
        let message = if filter_active {
            format!("No processes match \"{}\"", state.filter.trim())
        } else {
            "No processes found".to_string()
        };
        let body = Rect {
            x: inner.x,
            y: inner.y.saturating_add(1),
            width: inner.width,
            height: inner.height.saturating_sub(1),
        };
        frame.render_widget(
            Paragraph::new(message)
                .style(Style::default().fg(TEXT_MUTED))
                .alignment(Alignment::Center),
            body,
        );
    }
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = if state.filter_editing {
        Line::from(vec![
            Span::styled(
                " Search: ",
                Style::default()
                    .fg(ACCENT_EMERALD)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{}_", state.filter),
                Style::default().fg(TEXT_PRIMARY),
            ),
            Span::styled(
                "   [Enter] apply  [Esc] clear & cancel",
                Style::default().fg(TEXT_MUTED),
            ),
        ])
    } else if let Some(status) = state.active_status() {
        Line::from(vec![
            Span::styled(" ● ", Style::default().fg(ACCENT_CYAN)),
            Span::styled(status, Style::default().fg(TEXT_PRIMARY)),
        ])
    } else {
        Line::from(vec![
            hint("q", "Quit"),
            hint("/", "Search"),
            hint("c/m/p/n", "Sort"),
            hint("r", "Rev"),
            hint("Enter", "Inspect"),
            hint("Space", "Pause"),
            hint("+/-", "Rate"),
            hint("v", "Cores"),
            hint("s", "Settings"),
            hint("?", "Help"),
        ])
    };
    frame.render_widget(Paragraph::new(line), area);
}

fn hint<'a>(key: &'a str, label: &'a str) -> Span<'a> {
    Span::styled(
        format!(" {key}:{label}"),
        Style::default().fg(TEXT_MUTED),
    )
}

fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width.saturating_sub(4)).max(20);
    let h = height.min(area.height.saturating_sub(2)).max(8);
    let vertical = Layout::vertical([Constraint::Length(h)])
        .flex(Flex::Center)
        .split(area);
    Layout::horizontal([Constraint::Length(w)])
        .flex(Flex::Center)
        .split(vertical[0])[0]
}

fn render_process_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let popup = centered_rect(area, 58, 13);
    frame.render_widget(Clear, popup);
    let block = modal_block("Process Inspector");
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let Some(proc_info) = state.selected_process() else {
        frame.render_widget(
            Paragraph::new("Selected process is no longer running.")
                .style(Style::default().fg(ACCENT_AMBER)),
            inner,
        );
        return;
    };

    let lines = vec![
        kv_line("Name", proc_info.name.clone(), TEXT_PRIMARY),
        kv_line("PID", proc_info.pid.to_string(), ACCENT_CYAN),
        kv_line(
            "CPU Usage",
            format::percent(proc_info.cpu_percent),
            usage_color(proc_info.cpu_percent),
        ),
        kv_line(
            "CPU Time",
            format!("{:.2}s ({})", proc_info.cpu_time_secs, format::uptime(proc_info.cpu_time_secs as u64)),
            TEXT_PRIMARY,
        ),
        kv_line(
            "Working Set",
            format!(
                "{} ({} of RAM)",
                format::bytes(proc_info.memory_bytes),
                format::percent(proc_info.memory_percent)
            ),
            ACCENT_VIOLET,
        ),
        kv_line("Threads", proc_info.threads.to_string(), TEXT_PRIMARY),
        Line::raw(""),
        Line::from(Span::styled(
            "Note: Protected system processes may report 0 B without elevation.",
            Style::default().fg(TEXT_MUTED),
        )),
        Line::from(Span::styled(
            "[j/k] Next/Prev process   [Enter/Esc] Close",
            Style::default().fg(ACCENT_CYAN),
        )),
    ];

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn kv_line(key: &str, value: String, value_color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{key:<13}: "), Style::default().fg(TEXT_MUTED)),
        Span::styled(
            value,
            Style::default()
                .fg(value_color)
                .add_modifier(Modifier::BOLD),
        ),
    ])
}

fn render_settings_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let popup = centered_rect(area, 60, 13);
    frame.render_widget(Clear, popup);
    let block = modal_block("Settings");
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let cfg_path = state
        .config_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "none".to_string());

    let items = [
        ("Refresh Interval", format!("{} ms", state.config.interval_ms)),
        ("Default Sort", state.config.sort_by.label().to_string()),
        (
            "Sort Order",
            if state.config.sort_desc {
                "Descending".to_string()
            } else {
                "Ascending".to_string()
            },
        ),
        ("CPU View", state.config.core_view.label().to_string()),
        ("Save Config", "Press Enter or [w] to write TOML".to_string()),
    ];

    let mut lines = Vec::new();
    for (idx, (label, val)) in items.iter().enumerate() {
        let selected = idx == state.settings_row;
        let prefix = if selected { "▸ " } else { "  " };
        let style = if selected {
            Style::default()
                .bg(BG_SELECTED)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_PRIMARY)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{prefix}{label:<18}: "), style),
            Span::styled(
                val.clone(),
                if selected {
                    Style::default()
                        .bg(BG_SELECTED)
                        .fg(ACCENT_CYAN)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(ACCENT_CYAN)
                },
            ),
        ]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        format!("File: {}", format::truncate(&cfg_path, 50)),
        Style::default().fg(TEXT_MUTED),
    )));
    lines.push(Line::from(Span::styled(
        "[j/k] Select  [←/→] Change  [w] Save  [Esc] Close",
        Style::default().fg(ACCENT_CYAN),
    )));

    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_help_modal(frame: &mut Frame<'_>, area: Rect) {
    let popup = centered_rect(area, 62, 16);
    frame.render_widget(Clear, popup);
    let block = modal_block("Keyboard Shortcuts");
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = [
        ("q / Ctrl+C", "Quit application"),
        ("j / k / ↑ / ↓", "Move process selection"),
        ("PgUp / PgDn / g / G", "Page or jump to top/bottom"),
        ("Enter / i", "Inspect selected process"),
        ("/", "Search name/PID (spaces = AND)"),
        ("c / m / p / n / t / T", "Sort by CPU, Memory, PID, Name, Threads, Time"),
        ("Tab / r", "Cycle sort column / Reverse sort order"),
        ("Space / F5", "Pause or resume / Force immediate sample"),
        ("+ / -  or  ] / [", "Increase / decrease polling interval (±250ms)"),
        ("v", "Toggle CPU per-core bars / compact grid"),
        ("s", "Open settings & save config.toml"),
        ("? / F1", "Toggle this help dialog"),
    ];

    let lines: Vec<Line<'_>> = rows
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(
                    format!("{k:<22}"),
                    Style::default()
                        .fg(ACCENT_CYAN)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(*d, Style::default().fg(TEXT_PRIMARY)),
            ])
        })
        .chain(std::iter::once(Line::raw("")))
        .chain(std::iter::once(Line::from(Span::styled(
            "Press [Esc] or [?] to close",
            Style::default().fg(TEXT_MUTED),
        ))))
        .collect();

    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::demo::DemoSampler;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::time::Duration;

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_dashboard_at_standard_and_compact_sizes() {
        let mut demo = DemoSampler::new();
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(demo.next_snapshot(), Duration::from_millis(4));

        for (w, h) in [(112, 34), (120, 36), (80, 24)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).expect("terminal");
            terminal.draw(|f| render(f, &mut state)).expect("draw");
            let text = buffer_text(&terminal);
            assert!(text.contains("PULSE"));
            assert!(text.contains("WORKSTATION"));
            assert!(text.contains("CPU"));
            assert!(text.contains("Memory"));
            assert!(text.contains("Disks"));
            assert!(text.contains("Network"));
            assert!(text.contains("Processes"));
            assert!(text.contains("rust-analyzer.exe"));
            if w >= 100 {
                assert!(text.contains("?:Help"));
                assert!(text.contains("/:Search"));
            }
        }
    }

    #[test]
    fn renders_empty_filter_state() {
        let mut demo = DemoSampler::new();
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(demo.next_snapshot(), Duration::from_millis(4));
        state.filter = "definitely-not-running".to_string();
        state.filter_editing = true;
        state.sync_selection();

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal.draw(|f| render(f, &mut state)).expect("draw");
        let text = buffer_text(&terminal);
        assert!(text.contains("No processes match"));
        assert!(text.contains("0/"));
        assert!(text.contains("search:"));
        assert!(text.contains("Search:"));
    }

    #[test]
    fn renders_all_modals_cleanly() {
        let mut demo = DemoSampler::new();
        let mut state = AppState::new(Config::default(), None, true);
        state.apply_snapshot(demo.next_snapshot(), Duration::from_millis(4));

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).expect("terminal");

        state.modal = ActiveModal::ProcessDetail;
        terminal.draw(|f| render(f, &mut state)).expect("draw detail");
        assert!(buffer_text(&terminal).contains("Process Inspector"));

        state.modal = ActiveModal::Settings;
        terminal.draw(|f| render(f, &mut state)).expect("draw settings");
        assert!(buffer_text(&terminal).contains("Refresh Interval"));

        state.modal = ActiveModal::Help;
        terminal.draw(|f| render(f, &mut state)).expect("draw help");
        let help_text = buffer_text(&terminal);
        assert!(help_text.contains("Keyboard Shortcuts"));
        assert!(help_text.contains("Search name/PID"));
    }
}
