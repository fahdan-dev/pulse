//! Renders real Ratatui buffers from `pulse::ui::render` into crisp SVGs under
//! `docs/screenshots/` for documentation and visual inspection.

use pulse::config::Config;
use pulse::demo::DemoSampler;
use pulse::state::{ActiveModal, AppState};
use pulse::ui;
use pulse_core::Collector;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use ratatui::Terminal;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const DEFAULT_BG: (u8, u8, u8) = (15, 23, 42);
const DEFAULT_FG: (u8, u8, u8) = (226, 232, 240);

fn rgb_hex(color: Color, fallback: (u8, u8, u8)) -> String {
    let (r, g, b) = match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::White => (248, 250, 252),
        Color::Black => (15, 23, 42),
        _ => fallback,
    };
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn buffer_to_svg(buf: &Buffer, title: &str) -> String {
    let cols = buf.area.width as f64;
    let rows = buf.area.height as f64;
    let cell_w = 8.4;
    let cell_h = 18.0;
    let pad_x = 16.0;
    let pad_top = 42.0;
    let pad_bottom = 16.0;
    let width = cols * cell_w + pad_x * 2.0;
    let height = rows * cell_h + pad_top + pad_bottom;

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.0} {height:.0}">"##
    );
    let _ = writeln!(
        svg,
        r##"  <rect width="{width:.0}" height="{height:.0}" rx="10" fill="#0f172a" stroke="#334155" stroke-width="1"/>"##
    );
    // Window chrome header
    let _ = writeln!(
        svg,
        r##"  <rect x="1" y="1" width="{w:.0}" height="30" rx="9" fill="#1e293b"/>"##,
        w = width - 2.0
    );
    let _ = writeln!(
        svg,
        r##"  <circle cx="20" cy="16" r="5" fill="#ef4444"/><circle cx="38" cy="16" r="5" fill="#f59e0b"/><circle cx="56" cy="16" r="5" fill="#10b981"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <text x="{cx:.1}" y="20" text-anchor="middle" font-family="'Segoe UI', system-ui, sans-serif" font-size="12" fill="#94a3b8">{title}</text>"##,
        cx = width / 2.0,
        title = escape_xml(title),
    );
    let _ = writeln!(
        svg,
        r##"  <g font-family="'Cascadia Mono', 'JetBrains Mono', 'Consolas', monospace" font-size="14" xml:space="preserve">"##
    );

    // Background rects pass
    for y in 0..buf.area.height {
        let mut x = 0u16;
        while x < buf.area.width {
            let cell = &buf[(x, y)];
            let bg = cell.bg;
            let mut run = 1u16;
            while x + run < buf.area.width && buf[(x + run, y)].bg == bg {
                run += 1;
            }
            if bg != Color::Reset && bg != Color::Rgb(15, 23, 42) {
                let px = pad_x + x as f64 * cell_w;
                let py = pad_top + y as f64 * cell_h;
                let rw = run as f64 * cell_w + 0.4;
                let hex = rgb_hex(bg, DEFAULT_BG);
                let _ = writeln!(
                    svg,
                    r##"    <rect x="{px:.1}" y="{py:.1}" width="{rw:.1}" height="{cell_h:.1}" fill="{hex}"/>"##
                );
            }
            x += run;
        }
    }

    // Text glyphs pass
    for y in 0..buf.area.height {
        let py = pad_top + y as f64 * cell_h + 14.0;
        for x in 0..buf.area.width {
            let cell = &buf[(x, y)];
            let sym = cell.symbol();
            if sym.is_empty() || sym == " " {
                continue;
            }
            let px = pad_x + x as f64 * cell_w;
            let fg = rgb_hex(cell.fg, DEFAULT_FG);
            if sym == "█" {
                let ry = pad_top + y as f64 * cell_h + 2.0;
                let rh = cell_h - 4.0;
                let _ = writeln!(
                    svg,
                    r##"    <rect x="{px:.1}" y="{ry:.1}" width="{w:.1}" height="{rh:.1}" fill="{fg}"/>"##,
                    w = cell_w + 0.2
                );
                continue;
            }
            let weight = if cell.modifier.contains(Modifier::BOLD) {
                r#" font-weight="700""#
            } else {
                ""
            };
            let _ = writeln!(
                svg,
                r##"    <text x="{px:.1}" y="{py:.1}" fill="{fg}"{weight}>{}</text>"##,
                escape_xml(sym),
            );
        }
    }

    let _ = writeln!(svg, "  </g>");
    let _ = writeln!(svg, "</svg>");
    svg
}

fn sanitize_live(snapshot: &mut pulse_core::model::Snapshot) {
    use std::collections::HashMap;

    snapshot.system.hostname = "WORKSTATION".to_string();
    snapshot.system.username = "developer".to_string();
    snapshot.system.os_name = "Windows 11 (build 26100)".to_string();

    for volume in &mut snapshot.disks.volumes {
        volume.label = if volume.mount.eq_ignore_ascii_case("C:") {
            "System".to_string()
        } else {
            "Data".to_string()
        };
    }

    for interface in &mut snapshot.network.interfaces {
        interface.description = "Wi-Fi 6 802.11ax PCIe Adapter".to_string();
    }

    // Keep the shape of the live process list while removing real names.
    const ALIASES: [&str; 12] = [
        "browser.exe",
        "editor.exe",
        "terminal.exe",
        "sync-client.exe",
        "runtime.exe",
        "shell.exe",
        "security.exe",
        "monitor.exe",
        "chat.exe",
        "music.exe",
        "updater.exe",
        "service-host.exe",
    ];
    let mut names: HashMap<String, usize> = HashMap::new();
    for process in &mut snapshot.processes.processes {
        let key = process.name.clone();
        let index = match names.get(&key) {
            Some(index) => *index,
            None => {
                let index = names.len();
                names.insert(key, index);
                index
            }
        };
        process.name = ALIASES[index % ALIASES.len()].to_string();
    }
}

fn capture(state: &mut AppState, width: u16, height: u16, title: &str, out_path: &Path) {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal
        .draw(|frame| ui::render(frame, state))
        .expect("render");
    let buf = terminal.backend().buffer();
    let svg = buffer_to_svg(buf, title);
    fs::write(out_path, svg).expect("write svg");
    println!("wrote {}", out_path.display());
}

fn main() {
    let out_dir = Path::new("docs/screenshots");
    fs::create_dir_all(out_dir).expect("create docs/screenshots");

    // 1. Live Windows 11 dashboard capture with real sparkline history.
    if let Ok(mut collector) = Collector::new() {
        let mut live_state = AppState::new(Config::default(), None, false);
        for _ in 0..16 {
            sleep(Duration::from_millis(200));
            let t0 = Instant::now();
            let snap = collector.sample();
            live_state.apply_snapshot(snap, t0.elapsed());
        }
        sanitize_live(&mut live_state.snapshot);
        capture(
            &mut live_state,
            112,
            34,
            "pulse — Live Windows 11 Telemetry",
            &out_dir.join("dashboard-live.svg"),
        );
    }

    // 2. Demo dashboard + Process Inspector + Settings captures.
    let mut demo = DemoSampler::new();
    let mut demo_state = AppState::new(
        Config::default(),
        Some(PathBuf::from(r"%APPDATA%\pulse\config.toml")),
        true,
    );
    for _ in 0..24 {
        let snap = demo.next_snapshot();
        demo_state.apply_snapshot(snap, Duration::from_millis(9));
    }

    capture(
        &mut demo_state,
        112,
        34,
        "pulse — Dashboard View",
        &out_dir.join("dashboard.svg"),
    );

    demo_state.modal = ActiveModal::ProcessDetail;
    capture(
        &mut demo_state,
        112,
        34,
        "pulse — Process Inspector",
        &out_dir.join("process-inspector.svg"),
    );

    demo_state.modal = ActiveModal::Settings;
    capture(
        &mut demo_state,
        112,
        34,
        "pulse — Settings Overlay",
        &out_dir.join("settings.svg"),
    );
}
