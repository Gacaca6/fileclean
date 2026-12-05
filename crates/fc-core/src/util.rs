use std::time::{SystemTime, UNIX_EPOCH};

/// `1536` → `"1.5 KB"`.
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// `3.2` days → `"3 days"`, `400` → `"1 year"`.
pub fn human_age(days: f64) -> String {
    let d = days.max(0.0);
    let (n, unit) = if d < 1.0 {
        let h = (d * 24.0).round() as u64;
        return if h <= 1 {
            "just now".to_string()
        } else {
            format!("{h} hours")
        };
    } else if d < 30.0 {
        (d.floor() as u64, "day")
    } else if d < 365.0 {
        ((d / 30.0).floor() as u64, "month")
    } else {
        ((d / 365.0).floor() as u64, "year")
    };
    if n == 1 {
        format!("1 {unit}")
    } else {
        format!("{n} {unit}s")
    }
}

/// "3 days ago", or "just now" (never "just now ago").
pub fn human_ago(days: f64) -> String {
    let a = human_age(days);
    if a == "just now" {
        a
    } else {
        format!("{a} ago")
    }
}

/// "3 days old", or "today" for anything under a day.
pub fn human_old(days: f64) -> String {
    let a = human_age(days);
    if a == "just now" {
        "today".to_string()
    } else {
        format!("{a} old")
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(5 * 1024 * 1024 * 1024), "5.0 GB");
        assert_eq!(human_bytes(300 * 1024 * 1024), "300 MB");
    }

    #[test]
    fn ages() {
        assert_eq!(human_age(0.01), "just now");
        assert_eq!(human_age(1.5), "1 day");
        assert_eq!(human_age(45.0), "1 month");
        assert_eq!(human_age(800.0), "2 years");
        assert_eq!(human_ago(0.01), "just now");
        assert_eq!(human_ago(3.2), "3 days ago");
        assert_eq!(human_old(0.01), "today");
        assert_eq!(human_old(45.0), "1 month old");
    }
}
