use pulse::{config, demo, report, state, ui};

use config::{Config, SortColumn, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use demo::DemoSampler;
use pulse_core::format;
use pulse_core::model::Snapshot;
use pulse_core::Collector;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use state::{AppAction, AppState};
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct CliArgs {
    once: bool,
    demo: bool,
    benchmark: Option<usize>,
    interval_ms: Option<u64>,
    sort_by: Option<SortColumn>,
    config_path: Option<PathBuf>,
    show_help: bool,
    show_version: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut parsed = CliArgs {
        once: false,
        demo: false,
        benchmark: None,
        interval_ms: None,
        sort_by: None,
        config_path: None,
        show_help: false,
        show_version: false,
    };

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => parsed.show_help = true,
            "-V" | "--version" => parsed.show_version = true,
            "--once" => parsed.once = true,
            "--demo" => parsed.demo = true,
            "--benchmark" => {
                let count = match args.next() {
                    Some(v) => v
                        .parse::<usize>()
                        .map_err(|_| format!("invalid --benchmark count: {v}"))?,
                    None => 20,
                };
                parsed.benchmark = Some(count.clamp(1, 500));
            }
            "--interval" | "-i" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--interval requires a value in milliseconds".to_string())?;
                let ms = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --interval value: {val}"))?;
                parsed.interval_ms = Some(ms.clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS));
            }
            "--sort" | "-s" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--sort requires one of: cpu, mem, pid, name, thr, time".to_string())?;
                let col = SortColumn::parse(&val)
                    .ok_or_else(|| format!("unknown sort column '{val}' (use cpu, mem, pid, name, thr, time)"))?;
                parsed.sort_by = Some(col);
            }
            "--config" | "-c" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--config requires a file path".to_string())?;
                parsed.config_path = Some(PathBuf::from(val));
            }
            other => {
                return Err(format!("unknown argument '{other}' (run with --help)"));
            }
        }
    }

    Ok(parsed)
}

fn print_help() {
    println!(
        "pulse {} — lightweight cross-platform terminal system monitor

USAGE:
    pulse [OPTIONS]

OPTIONS:
    --once                 Sample once and print a plain-text summary
    --demo                 Run with synthetic telemetry instead of live OS APIs
    --benchmark [N]        Measure sampler latency and self-overhead over N samples
    -i, --interval <MS>    Polling interval in milliseconds ({MIN_INTERVAL_MS}..={MAX_INTERVAL_MS})
    -s, --sort <COL>       Initial process sort (cpu, mem, pid, name, thr, time)
    -c, --config <PATH>    Path to config.toml
    -h, --help             Print help information
    -V, --version          Print version information",
        env!("CARGO_PKG_VERSION")
    );
}

enum CollectorCmd {
    SetInterval(Duration),
    RefreshNow,
    Shutdown,
}

enum SamplerSource {
    Live(Collector),
    Demo(DemoSampler),
}

impl SamplerSource {
    fn sample(&mut self) -> Snapshot {
        match self {
            Self::Live(c) => c.sample(),
            Self::Demo(d) => d.next_snapshot(),
        }
    }
}

fn spawn_sampler(
    mut source: SamplerSource,
    initial_interval: Duration,
) -> (Receiver<(Snapshot, Duration)>, Sender<CollectorCmd>, JoinHandle<()>) {
    let (sample_tx, sample_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();

    let handle = thread::Builder::new()
        .name("pulse-collector".into())
        .spawn(move || {
            let mut interval = initial_interval;
            loop {
                let started = Instant::now();
                let snapshot = source.sample();
                let elapsed = started.elapsed();
                if sample_tx.send((snapshot, elapsed)).is_err() {
                    break;
                }

                // Wait for next tick or an immediate control command.
                let wait = interval.saturating_sub(elapsed);
                match cmd_rx.recv_timeout(wait) {
                    Ok(CollectorCmd::SetInterval(next)) => {
                        interval = next;
                        // Drain queued commands before next cycle.
                        while let Ok(cmd) = cmd_rx.try_recv() {
                            match cmd {
                                CollectorCmd::SetInterval(n) => interval = n,
                                CollectorCmd::RefreshNow => {}
                                CollectorCmd::Shutdown => return,
                            }
                        }
                    }
                    Ok(CollectorCmd::RefreshNow) => {}
                    Ok(CollectorCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        })
        .expect("spawn collector thread");

    (sample_rx, cmd_tx, handle)
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;
        terminal.clear()?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, LeaveAlternateScreen);
        default_hook(info);
    }));
}

fn run_once(args: &CliArgs, config: &Config) -> Result<(), String> {
    let snapshot = if args.demo {
        let mut demo = DemoSampler::new();
        demo.next_snapshot()
    } else {
        let mut collector = Collector::new().map_err(|e| e.to_string())?;
        // Brief pause after priming so CPU & network rates reflect real activity.
        thread::sleep(Duration::from_millis(250));
        collector.sample()
    };

    print!(
        "{}",
        report::render_once_report(&snapshot, config.sort_by, config.top_processes_once)
    );
    Ok(())
}

fn run_benchmark(samples: usize, interval_ms: u64, demo: bool) -> Result<(), String> {
    let mut source = if demo {
        SamplerSource::Demo(DemoSampler::new())
    } else {
        SamplerSource::Live(Collector::new().map_err(|e| e.to_string())?)
    };

    let mut durations_us = Vec::with_capacity(samples);
    let mut self_mem = 0u64;
    let mut self_cpu_max = 0.0f32;
    let mut self_cpu_sum = 0.0f64;
    let mut self_cpu_count = 0usize;
    let my_pid = std::process::id();
    let pause = Duration::from_millis(interval_ms.min(250));

    for _ in 0..samples {
        thread::sleep(pause);
        let t0 = Instant::now();
        let snap = source.sample();
        let us = t0.elapsed().as_micros() as u64;
        durations_us.push(us);
        if let Some(me) = snap.processes.processes.iter().find(|p| p.pid == my_pid) {
            self_mem = self_mem.max(me.memory_bytes);
            self_cpu_max = self_cpu_max.max(me.cpu_percent);
            self_cpu_sum += f64::from(me.cpu_percent);
            self_cpu_count += 1;
        }
    }

    durations_us.sort_unstable();
    let min_ms = durations_us.first().copied().unwrap_or(0) as f64 / 1000.0;
    let max_ms = durations_us.last().copied().unwrap_or(0) as f64 / 1000.0;
    let avg_ms = durations_us.iter().sum::<u64>() as f64 / durations_us.len().max(1) as f64 / 1000.0;
    let p95_idx = ((durations_us.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(durations_us.len().saturating_sub(1));
    let p95_ms = durations_us.get(p95_idx).copied().unwrap_or(0) as f64 / 1000.0;
    let self_cpu_avg = if self_cpu_count > 0 {
        (self_cpu_sum / self_cpu_count as f64) as f32
    } else {
        0.0
    };

    println!("pulse benchmark ({samples} samples, mode={})", if demo { "demo" } else { "live" });
    println!("  collect latency : min {min_ms:.2} ms | avg {avg_ms:.2} ms | p95 {p95_ms:.2} ms | max {max_ms:.2} ms");
    if self_mem > 0 {
        println!(
            "  pulse process   : peak working set {} | avg CPU {} | max CPU {}",
            format::bytes(self_mem),
            format::percent(self_cpu_avg),
            format::percent(self_cpu_max),
        );
    }
    Ok(())
}

fn run_tui(args: &CliArgs, config: Config, config_path: Option<PathBuf>, startup_warn: Option<String>) -> Result<(), String> {
    let source = if args.demo {
        SamplerSource::Demo(DemoSampler::new())
    } else {
        let collector = Collector::new().map_err(|e| e.to_string())?;
        // Brief initial prime gap so the first painted dashboard shows live rates.
        thread::sleep(Duration::from_millis(180));
        SamplerSource::Live(collector)
    };

    install_panic_hook();
    let mut guard = TerminalGuard::enter().map_err(|e| format!("terminal setup failed: {e}"))?;

    let initial_interval = Duration::from_millis(config.interval_ms);
    let mut state = AppState::new(config, config_path, args.demo);
    if let Some(warn) = startup_warn {
        state.set_status(warn);
    }

    let (sample_rx, cmd_tx, sampler_handle) = spawn_sampler(source, initial_interval);

    let mut dirty = true;
    let mut running = true;

    while running {
        while let Ok((snapshot, elapsed)) = sample_rx.try_recv() {
            state.apply_snapshot(snapshot, elapsed);
            dirty = true;
        }

        if dirty {
            guard
                .terminal
                .draw(|frame| ui::render(frame, &mut state))
                .map_err(|e| format!("render failed: {e}"))?;
            dirty = false;
        }

        if event::poll(Duration::from_millis(40)).map_err(|e| format!("input poll failed: {e}"))? {
            match event::read().map_err(|e| format!("input read failed: {e}"))? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    match state.handle_key(key) {
                        AppAction::None => {}
                        AppAction::Quit => running = false,
                        AppAction::IntervalChanged(ms) => {
                            let _ = cmd_tx.send(CollectorCmd::SetInterval(Duration::from_millis(ms)));
                        }
                        AppAction::ForceRefresh => {
                            let _ = cmd_tx.send(CollectorCmd::RefreshNow);
                        }
                        AppAction::SaveConfig => {
                            if let Some(path) = &state.config_path {
                                match state.config.save_to(path) {
                                    Ok(()) => state.set_status(format!("Saved {}", path.display())),
                                    Err(err) => state.set_status(err),
                                }
                            } else {
                                state.set_status("No config path available");
                            }
                        }
                    }
                    dirty = true;
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                _ => {}
            }
        }
    }

    let _ = cmd_tx.send(CollectorCmd::Shutdown);
    drop(guard);
    let _ = sampler_handle.join();
    Ok(())
}

fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(2);
        }
    };

    if args.show_help {
        print_help();
        return;
    }
    if args.show_version {
        println!("pulse {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let config_path = args.config_path.clone().or_else(Config::default_path);
    let (mut config, startup_warn) = match &config_path {
        Some(path) => match Config::load_from(path) {
            Ok(pair) => pair,
            Err(err) => {
                eprintln!("warning: {err}");
                (Config::default(), Some(err))
            }
        },
        None => (Config::default(), None),
    };

    if let Some(ms) = args.interval_ms {
        config.interval_ms = ms;
    }
    if let Some(col) = args.sort_by {
        config.sort_by = col;
    }
    config = config.clamped();

    let result = if let Some(samples) = args.benchmark {
        run_benchmark(samples, config.interval_ms, args.demo)
    } else if args.once {
        run_once(&args, &config)
    } else {
        run_tui(&args, config, config_path, startup_warn)
    };

    if let Err(err) = result {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
