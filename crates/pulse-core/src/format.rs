//! Human-readable formatting shared by the UI and the `--once` report.

/// Format a byte count with binary units (`KiB`, `MiB`, `GiB`, `TiB`).
pub fn bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// Compact byte rate, e.g. `1.2 MiB/s`.
pub fn rate(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0 B/s".to_string();
    }
    format!("{}/s", bytes(bytes_per_sec.round() as u64))
}

/// Format seconds as `3d 04h 12m`, `04h 12m`, or `12m 08s`.
pub fn uptime(total_secs: u64) -> String {
    let days = total_secs / 86_400;
    let hours = (total_secs % 86_400) / 3_600;
    let minutes = (total_secs % 3_600) / 60;
    let seconds = total_secs % 60;
    if days > 0 {
        format!("{days}d {hours:02}h {minutes:02}m")
    } else if hours > 0 {
        format!("{hours:02}h {minutes:02}m")
    } else {
        format!("{minutes:02}m {seconds:02}s")
    }
}

/// Format a percentage with no decimals below 10 and one above.
pub fn percent(value: f32) -> String {
    let value = value.clamp(0.0, 100.0);
    if value >= 10.0 {
        format!("{value:.0}%")
    } else {
        format!("{value:.1}%")
    }
}

/// Format a bit rate for network link speed.
pub fn bitrate(bits_per_sec: u64) -> String {
    if bits_per_sec == 0 {
        return "—".to_string();
    }
    let mut value = bits_per_sec as f64;
    let units = ["bps", "Kbps", "Mbps", "Gbps", "Tbps"];
    let mut unit = 0;
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", units[unit])
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

/// Truncate with an ellipsis, respecting a maximum display width.
pub fn truncate(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_with_binary_units() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1024), "1.00 KiB");
        assert_eq!(bytes(1536), "1.50 KiB");
        assert_eq!(bytes(16 * 1024 * 1024 * 1024), "16.0 GiB");
    }

    #[test]
    fn formats_rates() {
        assert_eq!(rate(0.0), "0 B/s");
        assert_eq!(rate(1024.0), "1.00 KiB/s");
        assert_eq!(rate(-4.0), "0 B/s");
    }

    #[test]
    fn formats_uptime() {
        assert_eq!(uptime(59), "00m 59s");
        assert_eq!(uptime(3_600 + 120), "01h 02m");
        assert_eq!(uptime(86_400 * 2 + 3_600 * 4 + 60 * 5), "2d 04h 05m");
    }

    #[test]
    fn truncates_on_char_boundaries() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello", 5), "hello");
        assert_eq!(truncate("hello", 4), "hel…");
        assert_eq!(truncate("héllo", 4), "hél…");
        assert_eq!(truncate("hello", 0), "");
    }

    #[test]
    fn formats_percentages() {
        assert_eq!(percent(4.25), "4.2%");
        assert_eq!(percent(42.6), "43%");
        assert_eq!(percent(120.0), "100%");
    }

    #[test]
    fn formats_link_speed() {
        assert_eq!(bitrate(0), "—");
        assert_eq!(bitrate(1_000_000_000), "1.0 Gbps");
    }
}
