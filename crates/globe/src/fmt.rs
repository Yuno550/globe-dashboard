//! Words and numbers for the HUD.

/// "now", "4m ago", "3h ago", "2d ago".
pub fn ago(now: f64, t: f64) -> String {
    if t.is_nan() || t <= 0.0 {
        return "not yet".into();
    }
    let s = ((now - t) / 1000.0).max(0.0);
    if s < 45.0 {
        "now".into()
    } else if s < 3600.0 {
        format!("{}m ago", (s / 60.0).round().max(1.0))
    } else if s < 86_400.0 {
        format!("{}h ago", (s / 3600.0).floor())
    } else {
        format!("{}d ago", (s / 86_400.0).floor())
    }
}

/// When a pin's item happened, or a rocket's planned liftoff: "REPORTED 4M AGO",
/// "LIFTOFF IN 5H", or the date alone when no hour is set (unit "day").
pub fn event_time(now: f64, e: &globe_core::model::Event) -> String {
    if e.t.is_nan() || e.t <= 0.0 {
        return "TIME NOT GIVEN".into();
    }
    if e.kind == "aurora" {
        return format!("FORECAST FOR {} UTC", utc_clock(e.t).get(..5).unwrap_or(""));
    }
    // A warning can be out before it takes effect.
    if e.kind != "launch" && e.t > now + 60_000.0 {
        return format!("STARTS IN {}", until(now, e.t).to_uppercase());
    }
    if e.kind != "launch" {
        return format!("REPORTED {}", ago(now, e.t).to_uppercase());
    }
    if e.unit == "day" {
        return format!("LIFTOFF {}, TIME NOT SET", utc_stamp(e.t).split(' ').next().unwrap_or_default());
    }
    if e.t > now {
        format!("LIFTOFF IN {}", until(now, e.t).to_uppercase())
    } else {
        format!("LIFTOFF WAS DUE {}", ago(now, e.t).to_uppercase())
    }
}

/// "18:42:07" in UTC from milliseconds.
pub fn utc_clock(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let d = secs.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", d / 3600, (d % 3600) / 60, d % 60)
}

/// "2026-12-17 14:05 UTC" from milliseconds.
pub fn utc_stamp(ms: f64) -> String {
    let secs = (ms / 1000.0).floor() as i64;
    let (days, d) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days since 1970 to a calendar date (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", d / 3600, (d % 3600) / 60)
}

/// "SOURCE · fetched 4m ago".
pub fn provenance(source: &str, fetched_at: f64, now: f64) -> String {
    let src = if source.is_empty() { "Unknown source" } else { source };
    format!("{} · fetched {}", src, ago(now, fetched_at))
}

pub fn level_word(level: u8) -> &'static str {
    match level {
        0 => "QUIET",
        1 => "WATCH",
        2 => "HEADS-UP",
        _ => "MAJOR",
    }
}

/// Pin colours: red bad, green good, cyan neutral, amber weather.
pub fn mood_color(mood: &str) -> &'static str {
    match mood {
        "bad" => "#ff4d5e",
        "good" => "#3ee6a0",
        "weather" => "#ffb547",
        _ => "#36dcff",
    }
}

/// Pin colours for kinds that read better in their own colour than their mood's.
pub fn kind_color(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "aurora" => "#7dffb0",
        "buoy" => "#8fd8ff",
        "river" => "#4d8dff",
        "volcano" => "#ff8a3d",
        "launch" => "#ffe27a",
        _ => return None,
    })
}

/// A length of time in seconds as "45s", "12m", "3h" or "2d".
pub fn span(secs: f64) -> String {
    let s = secs.max(0.0);
    if s < 60.0 {
        format!("{:.0}s", s)
    } else if s < 3600.0 {
        format!("{:.0}m", (s / 60.0).round())
    } else if s < 86_400.0 {
        format!("{:.0}h", (s / 3600.0).round())
    } else {
        format!("{:.0}d", (s / 86_400.0).round())
    }
}

/// How long until `t`, as `span` words.
pub fn until(now: f64, t: f64) -> String {
    span((t - now) / 1000.0)
}

pub fn km(n: f64) -> String {
    if n >= 10_000.0 {
        format!("{:.0}K KM", n / 1000.0)
    } else {
        format!("{:.0} KM", n)
    }
}

/// A distance in miles or kilometres: "250 KM", "155 MI", "12.5 MI".
pub fn dist(km: f64, miles: bool) -> String {
    let (n, u) = if miles { (km * 0.621_371, "MI") } else { (km, "KM") };
    if n < 10.0 {
        format!("{n:.1} {u}")
    } else {
        format!("{n:.0} {u}")
    }
}

/// Height in feet (miles mode) or metres.
pub fn height(m: f64, miles: bool) -> String {
    if miles {
        format!("{:.0} FT", m * 3.280_84)
    } else {
        format!("{m:.0} M")
    }
}

/// Speed in knots, the unit planes report in.
pub fn knots(ms: f64) -> String {
    format!("{:.0} KT", ms * 1.943_844)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_and_heights() {
        assert_eq!(dist(250.0, false), "250 KM");
        assert_eq!(dist(250.0, true), "155 MI");
        assert_eq!(dist(5.0, false), "5.0 KM");
        assert_eq!(height(10_000.0, true), "32808 FT");
        assert_eq!(knots(250.0), "486 KT");
    }

    #[test]
    fn words() {
        let now = 1_797_328_800_000.0;
        assert_eq!(ago(now, now - 10_000.0), "now");
        assert_eq!(ago(now, now - 240_000.0), "4m ago");
        assert_eq!(ago(now, now - 3.5 * 3_600_000.0), "3h ago");
        assert_eq!(ago(now, 0.0), "not yet");
        let mut e = globe_core::model::Event { kind: "launch".into(), t: now + 5.0 * 3_600_000.0, ..Default::default() };
        assert_eq!(event_time(now, &e), "LIFTOFF IN 5H");
        assert_eq!(event_time(e.t + 240_000.0, &e), "LIFTOFF WAS DUE 4M AGO");
        e.unit = "day".into();
        assert!(event_time(now, &e).ends_with(", TIME NOT SET"));
        e.kind = "quake".into();
        assert_eq!(event_time(e.t + 240_000.0, &e), "REPORTED 4M AGO");
        // A warning for later isn't "reported now", and an item with no time isn't "not yet".
        e.unit = String::new();
        e.kind = "wxalert".into();
        e.t = now + 5.0 * 3_600_000.0;
        assert_eq!(event_time(now, &e), "STARTS IN 5H");
        e.kind = "aurora".into();
        assert_eq!(event_time(now, &e), "FORECAST FOR 15:00 UTC");
        e.kind = "volcano".into();
        e.t = 0.0;
        assert_eq!(event_time(now, &e), "TIME NOT GIVEN");
        assert_eq!(utc_clock(now), "10:00:00");
        assert_eq!(utc_stamp(now), "2026-12-15 10:00 UTC");
        assert_eq!(utc_stamp(0.0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_stamp(951_782_400_000.0), "2000-02-29 00:00 UTC");
        assert_eq!(provenance("USGS", now - 240_000.0, now), "USGS · fetched 4m ago");
        assert_eq!(provenance("", now, now), "Unknown source · fetched now");
        assert_eq!(km(14_000.0), "14K KM");
        assert_eq!(span(30.0), "30s");
        assert_eq!(span(1800.0), "30m");
        assert_eq!(span(86_400.0), "1d");
        assert_eq!(until(now, now + 120_000.0), "2m");
    }
}
