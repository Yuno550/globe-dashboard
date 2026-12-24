//! Directions between two places: the route the server hands to the globe, and
//! the words shown for its steps, length and time.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// Ways of travelling: the key, the button's word, and the longest straight line
/// (km) the app asks the volunteer-run server for.
pub const MODES: [(&str, &str, f64); 3] = [("car", "DRIVE", 1500.0), ("bike", "CYCLE", 400.0), ("foot", "WALK", 150.0)];

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Route {
    /// "car", "bike" or "foot".
    pub mode: String,
    pub km: f64,
    /// Travel time in minutes, with no live traffic in it.
    pub min: f64,
    /// [lat, lon] along the way.
    pub line: Vec<[f64; 2]>,
    pub steps: Vec<Step>,
    /// How far the nearest road or path is from the start and the end asked for, in metres.
    pub off_m: [f64; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Step {
    pub text: String,
    /// Length of the step, from this turn to the next.
    pub km: f64,
    pub lat: f64,
    pub lon: f64,
}

/// "1st", "2nd", "3rd", "4th", "11th", "21st".
fn nth(n: u64) -> String {
    let end = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

/// One OSRM maneuver in plain words. `road` is the road's name (or its number), if it has one.
pub fn step_text(kind: &str, modifier: &str, road: &str, exit: Option<u64>, ferry: bool) -> String {
    let onto = if road.is_empty() { String::new() } else { format!(" onto {road}") };
    let on = if road.is_empty() { String::new() } else { format!(" on {road}") };
    if ferry && !matches!(kind, "arrive") {
        return if road.is_empty() { "Take the ferry".into() } else { format!("Take the ferry: {road}") };
    }
    let turn = match modifier {
        "uturn" => "Make a U-turn".to_string(),
        "straight" | "" => "Go straight".to_string(),
        m if m.starts_with("slight ") => format!("Bear {}", &m[7..]),
        m if m.starts_with("sharp ") => format!("Turn sharply {}", &m[6..]),
        m => format!("Turn {m}"),
    };
    // Which side to keep to where the road splits or joins.
    let side = modifier.rsplit(' ').next().filter(|s| matches!(*s, "left" | "right"));
    match kind {
        "depart" => format!("Start{on}"),
        "arrive" => match side {
            Some(s) => format!("Arrive, on your {s}"),
            None => "Arrive".into(),
        },
        "new name" => format!("Continue{onto}"),
        "continue" if matches!(modifier, "straight" | "") => format!("Continue{on}"),
        "merge" => format!("Merge{}{onto}", side.map(|s| format!(" {s}")).unwrap_or_default()),
        "on ramp" => format!("Take the ramp{}{onto}", side.map(|s| format!(" on the {s}")).unwrap_or_default()),
        "off ramp" => format!("Take the exit{}{onto}", side.map(|s| format!(" on the {s}")).unwrap_or_default()),
        "fork" => format!("Keep {}{onto}", side.unwrap_or("straight on")),
        "roundabout" | "rotary" => match exit {
            Some(n) => format!("At the roundabout, take the {} exit{onto}", nth(n)),
            None => format!("Enter the roundabout{onto}"),
        },
        "exit roundabout" | "exit rotary" => format!("Leave the roundabout{onto}"),
        "roundabout turn" => format!("At the roundabout, {}{onto}", turn.to_lowercase()),
        _ => format!("{turn}{onto}"),
    }
}

/// "350 ft", "1.2 mi", "340 m", "12 km".
pub fn length(km: f64, miles: bool) -> String {
    let (big, unit) = if miles { (km / 1.609_344, "mi") } else { (km, "km") };
    if miles && big < 0.1 {
        return format!("{:.0} ft", (km * 3280.84 / 10.0).round() * 10.0);
    }
    if !miles && big < 0.95 {
        return format!("{:.0} m", (km * 100.0).round() * 10.0);
    }
    if big < 9.95 {
        format!("{big:.1} {unit}")
    } else {
        format!("{} {unit}", crate::geo::commas(big.round()))
    }
}

/// "1 min", "48 min", "2 h 5 min".
pub fn time(min: f64) -> String {
    let m = min.max(0.0).round().max(1.0) as u64;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Why a trip shouldn't be asked for at all, if so: bad places, the same place twice, or too far.
pub fn refuse(mode: &str, from: (f64, f64), to: (f64, f64)) -> Option<String> {
    let Some((_, _, most)) = MODES.iter().find(|m| m.0 == mode) else { return Some("Unknown way of travelling.".into()) };
    let ok = |p: (f64, f64)| p.0.is_finite() && p.1.is_finite() && p.0.abs() <= 90.0 && p.1.abs() <= 180.0;
    if !ok(from) || !ok(to) {
        return Some("Those places aren't on the map.".into());
    }
    let km = crate::geo::distance_km(from.0, from.1, to.0, to.1);
    if km < 0.01 {
        return Some("The start and the end are the same place.".into());
    }
    if km > *most {
        let word = match mode {
            "car" => "drive",
            "bike" => "ride",
            _ => "walk",
        };
        return Some(format!(
            "Too far to {word}: {} km in a straight line, and this app asks the shared server for at most {} km.",
            crate::geo::commas(km.round()),
            crate::geo::commas(*most)
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_read_like_directions() {
        for (kind, modifier, road, exit, want) in [
            ("depart", "right", "Broadway", None, "Start on Broadway"),
            ("depart", "", "", None, "Start"),
            ("turn", "left", "Canal Street", None, "Turn left onto Canal Street"),
            ("turn", "slight right", "", None, "Bear right"),
            ("turn", "sharp left", "A1", None, "Turn sharply left onto A1"),
            ("continue", "uturn", "Bowery", None, "Make a U-turn onto Bowery"),
            ("continue", "straight", "Bowery", None, "Continue on Bowery"),
            ("new name", "straight", "4th Avenue", None, "Continue onto 4th Avenue"),
            ("end of road", "right", "Main St", None, "Turn right onto Main St"),
            ("merge", "slight left", "I 95", None, "Merge left onto I 95"),
            ("on ramp", "slight right", "I 278", None, "Take the ramp on the right onto I 278"),
            ("off ramp", "right", "", None, "Take the exit on the right"),
            ("fork", "slight left", "I 495", None, "Keep left onto I 495"),
            ("roundabout", "right", "Rue A", Some(2), "At the roundabout, take the 2nd exit onto Rue A"),
            ("rotary", "right", "", Some(11), "At the roundabout, take the 11th exit"),
            ("exit roundabout", "right", "Rue A", Some(2), "Leave the roundabout onto Rue A"),
            ("arrive", "left", "", None, "Arrive, on your left"),
            ("arrive", "", "", None, "Arrive"),
            ("something new", "left", "X", None, "Turn left onto X"),
        ] {
            assert_eq!(step_text(kind, modifier, road, exit, false), want, "{kind} {modifier}");
        }
        assert_eq!(step_text("notification", "straight", "Staten Island Ferry", None, true), "Take the ferry: Staten Island Ferry");
    }

    #[test]
    fn lengths_and_times() {
        assert_eq!(length(0.1, true), "330 ft");
        assert_eq!(length(1.609_344, true), "1.0 mi");
        assert_eq!(length(0.344, false), "340 m");
        assert_eq!(length(0.96, false), "1.0 km");
        assert_eq!(length(1234.4, false), "1,234 km");
        assert_eq!(time(0.2), "1 min");
        assert_eq!(time(59.6), "1 h");
        assert_eq!(time(125.0), "2 h 5 min");
    }

    #[test]
    fn only_sensible_trips_are_asked_for() {
        let (ny, dc, lisbon) = ((40.71, -74.0), (38.9, -77.04), (38.72, -9.14));
        assert_eq!(refuse("car", ny, dc), None);
        assert!(refuse("foot", ny, dc).unwrap().starts_with("Too far to walk"));
        assert!(refuse("car", ny, lisbon).unwrap().contains("at most 1,500 km"));
        assert!(refuse("car", ny, ny).unwrap().contains("same place"));
        assert!(refuse("car", (91.0, 0.0), ny).is_some() && refuse("car", (f64::NAN, 0.0), ny).is_some());
        assert!(refuse("rocket", ny, dc).is_some());
    }
}
