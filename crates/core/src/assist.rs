//! The assistant's fixed set of actions on the globe.
//!
//! A model (a cloud one with the user's own key, or the small local one) can
//! only ask for these: move the view, switch a layer, open a public road
//! camera, lock onto a plane, ship or satellite, open the alert list or an
//! incident dossier, search, and set the time window. Nothing here reaches
//! outside the app: no messages, no browsing, no code, no settings.
//!
//! The server reads the model's tool calls into an [`Action`] and checks it
//! with [`Action::checked`]; the page runs it and shows [`Action::label`].

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// What can be locked onto. Things only, never people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(rename_all = "snake_case"))]
pub enum TrackKind {
    Plane,
    Ship,
    Satellite,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(tag = "act", rename_all = "snake_case"))]
pub enum Action {
    /// Move the camera to a place by name or "lat, lon".
    FlyTo {
        place: String,
    },
    /// Show or hide one layer by its key in the layer list.
    SetLayer {
        layer: String,
        on: bool,
    },
    /// Open the public road camera nearest to a place.
    OpenCamera {
        place: String,
    },
    /// Lock onto a plane (call sign), ship (name) or satellite (name).
    Track {
        kind: TrackKind,
        name: String,
    },
    StopTracking,
    /// Open the list of incident dossiers (the current big alerts).
    ShowAlerts,
    /// Open the dossier or card for one event, by its id or words from its title.
    ShowDossier {
        event: String,
    },
    /// The search box: places first, then events.
    Search {
        query: String,
    },
    /// Only show events from the last `hours` (0 shows everything again).
    SetTimeWindow {
        hours: f64,
    },
}

/// The tool names, in the order they are offered to a model.
pub const NAMES: &[&str] =
    &["fly_to", "set_layer", "open_camera", "track", "stop_tracking", "show_alerts", "show_dossier", "search", "set_time_window"];

/// The longest time window, a week (the history the app keeps).
pub const MAX_HOURS: f64 = 168.0;

/// Upstream and model text as one plain line: no control characters, no
/// markup brackets, at most `n` characters.
pub fn plain(s: &str, n: usize) -> String {
    let t: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !matches!(c, '<' | '>')).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect()
}

impl Action {
    /// Checks and tidies an action from a model. `layers` are the layer keys
    /// the page has; anything else is refused with a plain reason.
    pub fn checked(self, layers: &[String]) -> Result<Action, String> {
        let text = |s: String, what: &str| {
            let t = plain(&s, 80);
            if t.is_empty() {
                Err(format!("{what} is empty"))
            } else {
                Ok(t)
            }
        };
        Ok(match self {
            Action::FlyTo { place } => Action::FlyTo { place: text(place, "place")? },
            Action::OpenCamera { place } => Action::OpenCamera { place: text(place, "place")? },
            Action::Search { query } => Action::Search { query: text(query, "search")? },
            Action::ShowDossier { event } => Action::ShowDossier { event: text(event, "event")? },
            Action::Track { kind, name } => Action::Track { kind, name: text(name, "name")? },
            Action::SetLayer { layer, on } => {
                let k = layer.trim().to_ascii_lowercase();
                if !layers.iter().any(|l| *l == k) {
                    return Err(format!("no layer called \"{}\"", plain(&layer, 30)));
                }
                Action::SetLayer { layer: k, on }
            }
            Action::SetTimeWindow { hours } => {
                if !hours.is_finite() || hours < 0.0 {
                    return Err("the time window must be 0 or more hours".into());
                }
                Action::SetTimeWindow { hours: hours.min(MAX_HOURS) }
            }
            a @ (Action::StopTracking | Action::ShowAlerts) => a,
        })
    }

    /// The line the console shows, like "FLYING TO OSLO". `layer_name` turns a
    /// layer key into its name in the list.
    pub fn label(&self, layer_name: &dyn Fn(&str) -> String) -> String {
        let up = |s: &str| plain(s, 60).to_uppercase();
        match self {
            Action::FlyTo { place } => format!("FLYING TO {}", up(place)),
            Action::SetLayer { layer, on } => format!("LAYER: {} {}", up(&layer_name(layer)), if *on { "ON" } else { "OFF" }),
            Action::OpenCamera { place } => format!("CAMERA NEAR {}", up(place)),
            Action::Track { kind, name } => {
                let k = match kind {
                    TrackKind::Plane => "PLANE",
                    TrackKind::Ship => "SHIP",
                    TrackKind::Satellite => "SATELLITE",
                };
                format!("LOCKING ON {k} {}", up(name))
            }
            Action::StopTracking => "LOCK RELEASED".into(),
            Action::ShowAlerts => "ALERTS OPEN".into(),
            Action::ShowDossier { event } => format!("DOSSIER: {}", up(event)),
            Action::Search { query } => format!("SEARCHING {}", up(query)),
            Action::SetTimeWindow { hours } if *hours <= 0.0 => "TIME WINDOW: ALL".into(),
            Action::SetTimeWindow { hours } => format!("TIME WINDOW: LAST {} H", (hours * 10.0).round() / 10.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers() -> Vec<String> {
        ["ships", "planes", "quake"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn checks_layers_text_and_hours() {
        let l = layers();
        assert_eq!(
            Action::SetLayer { layer: " Ships ".into(), on: true }.checked(&l),
            Ok(Action::SetLayer { layer: "ships".into(), on: true })
        );
        assert!(Action::SetLayer { layer: "settings".into(), on: true }.checked(&l).is_err());
        assert!(Action::FlyTo { place: "  \n ".into() }.checked(&l).is_err());
        assert_eq!(
            Action::FlyTo { place: "<b>Oslo</b>\u{7}".into() }.checked(&l),
            Ok(Action::FlyTo { place: "bOslo/b".into() }),
            "no markup brackets or control characters survive"
        );
        assert_eq!(Action::SetTimeWindow { hours: 9999.0 }.checked(&l), Ok(Action::SetTimeWindow { hours: MAX_HOURS }));
        assert!(Action::SetTimeWindow { hours: f64::NAN }.checked(&l).is_err());
        assert!(Action::SetTimeWindow { hours: -1.0 }.checked(&l).is_err());
        let long = "x".repeat(500);
        match (Action::Search { query: long }).checked(&l).unwrap() {
            Action::Search { query } => assert_eq!(query.len(), 80),
            _ => unreachable!(),
        }
    }

    #[test]
    fn console_lines() {
        let name = |k: &str| if k == "ships" { "Ships".to_string() } else { k.to_string() };
        assert_eq!(Action::FlyTo { place: "Oslo".into() }.label(&name), "FLYING TO OSLO");
        assert_eq!(Action::SetLayer { layer: "ships".into(), on: true }.label(&name), "LAYER: SHIPS ON");
        assert_eq!(Action::Track { kind: TrackKind::Plane, name: "baw12".into() }.label(&name), "LOCKING ON PLANE BAW12");
        assert_eq!(Action::SetTimeWindow { hours: 0.0 }.label(&name), "TIME WINDOW: ALL");
        assert_eq!(Action::SetTimeWindow { hours: 6.0 }.label(&name), "TIME WINDOW: LAST 6 H");
    }

    #[test]
    fn reads_from_json_by_tool_name() {
        let a: Action = serde_json::from_str(r#"{"act":"fly_to","place":"Oslo"}"#).unwrap();
        assert_eq!(a, Action::FlyTo { place: "Oslo".into() });
        let a: Action = serde_json::from_str(r#"{"act":"track","kind":"satellite","name":"ISS"}"#).unwrap();
        assert_eq!(a, Action::Track { kind: TrackKind::Satellite, name: "ISS".into() });
        let a: Action = serde_json::from_str(r#"{"act":"show_alerts"}"#).unwrap();
        assert_eq!(a, Action::ShowAlerts);
        assert!(serde_json::from_str::<Action>(r#"{"act":"send_email","to":"x"}"#).is_err(), "no other actions exist");
        assert!(serde_json::from_str::<Action>(r#"{"act":"track","kind":"person","name":"x"}"#).is_err(), "things only");
        for n in NAMES {
            assert!(!n.is_empty());
        }
        let back = serde_json::to_string(&Action::SetLayer { layer: "ships".into(), on: false }).unwrap();
        assert_eq!(back, r#"{"act":"set_layer","layer":"ships","on":false}"#);
    }
}
