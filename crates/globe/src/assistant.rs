//! The page side of the talk-to-the-app assistant (web/assistant.js draws
//! its console). The server asks the model; this runs the checked actions it
//! sends back on the globe, describes the current view, and lends the
//! assistant the existing voice: push-to-talk through the local speech model,
//! answers read aloud with Kokoro or the browser's voice.

use crate::{talk, ui, App, Target, APP};
use globe_core::assist::{plain, Action, TrackKind, MAX_HOURS};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

thread_local! {
    /// Only events from the last this many hours are drawn; 0 shows all.
    static HOURS: Cell<f64> = const { Cell::new(0.0) };
}

/// The time window set by the assistant: true when an event at `t` shows.
pub fn in_window(t: f64) -> bool {
    let h = HOURS.with(|h| h.get());
    h <= 0.0 || inside(t, h, crate::now())
}

/// The window moves with the clock: "the last 6 hours" stays 6 hours in a page left open.
fn inside(t: f64, hours: f64, now: f64) -> bool {
    t >= now - hours * 3_600_000.0
}

fn app() -> Option<Rc<RefCell<App>>> {
    APP.with(|s| s.borrow().clone())
}

/// What the view shows now, for the model: the camera, the layers (keys,
/// names, on or off), what is selected or locked onto, and the time window.
#[wasm_bindgen]
pub fn assistant_context() -> String {
    let Some(app) = app() else { return "{}".into() };
    let Ok(a) = app.try_borrow() else { return "{}".into() };
    let layers: Vec<serde_json::Value> =
        ui::LAYERS.iter().map(|(k, name, _)| serde_json::json!({"key": k, "name": name, "on": !a.off.contains(*k)})).collect();
    let selected = a
        .selected
        .as_ref()
        .and_then(|id| a.event(id))
        .map(|e| format!("event [{}] {}", e.id, plain(&e.title, 80)))
        .or_else(|| {
            a.sel_plane.as_ref().and_then(|id| a.plane(id)).map(|p| format!("plane {}", if p.cs.is_empty() { &p.id } else { &p.cs }))
        })
        .or_else(|| a.sel_ship.as_ref().and_then(|id| a.ship(id)).map(|s| format!("ship {}", plain(&s.name, 40))))
        .unwrap_or_default();
    serde_json::json!({
        "lat": a.view.lat,
        "lon": a.view.lon,
        "zoom": a.view.zoom,
        "layers": layers,
        "selected": selected,
        "tracking": a.target_name(),
        "window_h": HOURS.with(|h| h.get()),
    })
    .to_string()
}

/// Runs one action the server checked. Answers the console line: what was
/// done ("FLYING TO OSLO"), or why not ("NO PLANE CALLED BAW12 ON THE GLOBE").
#[wasm_bindgen]
pub fn assistant_run(action_json: &str) -> String {
    let Ok(act) = serde_json::from_str::<Action>(action_json) else { return "UNKNOWN ACTION SKIPPED".into() };
    let layer_keys: Vec<String> = ui::LAYERS.iter().map(|l| l.0.to_string()).collect();
    let Ok(act) = act.checked(&layer_keys) else { return "ACTION REFUSED".into() };
    let Some(app) = app() else { return "THE GLOBE ISN'T READY".into() };
    let Ok(mut a) = app.try_borrow_mut() else { return "THE GLOBE IS BUSY, TRY AGAIN".into() };
    a.assistant_do(&act)
}

/// Reads an answer aloud (Kokoro when downloaded, else the browser's voice).
#[wasm_bindgen]
pub fn assistant_speak(text: &str) {
    talk::speak(&plain(text, 1500));
}

/// Push-to-talk: records until [`assistant_stop_listening`] (or 15 s), then
/// turns the words into text with the local speech model on this computer.
#[wasm_bindgen]
pub async fn assistant_listen() -> Result<JsValue, JsValue> {
    let app = app().ok_or_else(|| JsValue::from_str("The globe isn't ready."))?;
    talk::refresh_voice(&app).await;
    let ready = app.borrow().talk.voice.as_ref().and_then(|v| v.get("ready")).and_then(|v| v.as_bool()) == Some(true);
    if !ready {
        return Err(JsValue::from_str("No speech model on this computer yet. Add a free one in Tools, Voice and Ask, or type instead."));
    }
    let samples = talk::record(&app, 15_000.0).await.map_err(|e| JsValue::from_str(&e))?;
    if samples.len() < 4000 {
        return Err(JsValue::from_str("That was too short. Hold the key while you talk."));
    }
    let text = talk::transcribe(&samples).await.map_err(|e| JsValue::from_str(&format!("Speech model: {e}")))?;
    Ok(JsValue::from_str(&text))
}

/// With no model at all, the plain command words still work ("fly to Oslo",
/// "ships on"): runs them like the command bar. False when it isn't a command.
#[wasm_bindgen]
pub fn assistant_command(text: &str, spoken: bool) -> bool {
    use globe_core::command::{parse, Command};
    if matches!(parse(text), Command::Unknown(_) | Command::Ask(_) | Command::Help) {
        return false;
    }
    let Some(app) = app() else { return false };
    app.borrow_mut().talk.from_assistant = true;
    talk::submit(&app, text, spoken);
    app.borrow_mut().talk.from_assistant = false;
    true
}

#[wasm_bindgen]
pub fn assistant_stop_listening() {
    if let Some(app) = app() {
        if let Ok(mut a) = app.try_borrow_mut() {
            a.talk.stop_rec = true;
        }
    }
}

fn up(s: &str) -> String {
    plain(s, 40).to_uppercase()
}

impl App {
    fn assistant_do(&mut self, act: &Action) -> String {
        let label = act.label(&|k: &str| ui::LAYERS.iter().find(|l| l.0 == k).map(|l| l.1.to_string()).unwrap_or_else(|| k.to_string()));
        match act {
            Action::FlyTo { place } => match self.find_place(place) {
                Some((lat, lon, zoom, name)) => {
                    self.aim(&name);
                    self.fly_to(lat, lon, zoom);
                    format!("FLYING TO {}", up(&name))
                }
                None => format!("NO PLACE CALLED {} IN THE PLACE LIST", up(place)),
            },
            Action::SetLayer { layer, on } => {
                if self.off.contains(layer.as_str()) == *on {
                    self.toggle_layer(layer);
                }
                label
            }
            Action::OpenCamera { place } => {
                let Some((lat, lon, _, name)) = self.find_place(place) else {
                    return format!("NO PLACE CALLED {} IN THE PLACE LIST", up(place));
                };
                let near = self
                    .cams
                    .cams
                    .iter()
                    .map(|c| (crate::distance_km(lat, lon, c.2, c.3), c.0.clone()))
                    .filter(|(d, _)| *d <= 150.0)
                    .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                match near {
                    Some((_, id)) => {
                        if self.off.contains("cams") {
                            self.toggle_layer("cams");
                        }
                        self.select_cam(&id);
                        format!("CAMERA NEAR {}", up(&name))
                    }
                    None => format!("NO PUBLIC CAMERA WITHIN 150 KM OF {}", up(&name)),
                }
            }
            Action::Track { kind, name } => {
                let q = name.trim().to_lowercase().replace(' ', "");
                let Some(d) = self.data.as_ref() else { return "THE LIVE DATA HASN'T ARRIVED YET".into() };
                let target = match kind {
                    TrackKind::Plane => d
                        .planes
                        .iter()
                        .find(|p| p.cs.trim().to_lowercase() == q || p.id.to_lowercase() == q)
                        .map(|p| Target::Plane(p.id.clone())),
                    TrackKind::Ship => d
                        .ships
                        .iter()
                        .find(|s| s.name.trim().to_lowercase().replace(' ', "") == q || s.id == q)
                        .map(|s| Target::Ship(s.id.clone())),
                    TrackKind::Satellite => d
                        .sats
                        .iter()
                        .find(|s| s.name.to_lowercase().replace(' ', "") == q)
                        .or_else(|| d.sats.iter().find(|s| s.name.to_lowercase().replace(' ', "").contains(&q)))
                        .map(|s| Target::Sat(s.id)),
                };
                match target {
                    Some(Target::Plane(id)) => {
                        self.select_plane(&id, false);
                        self.track(Target::Plane(id));
                        label
                    }
                    Some(Target::Ship(id)) => {
                        self.select_ship(&id, false);
                        self.track(Target::Ship(id));
                        label
                    }
                    Some(Target::Sat(id)) => {
                        self.select_sat(id);
                        self.track(Target::Sat(id));
                        label
                    }
                    _ => {
                        let what = match kind {
                            TrackKind::Plane => "PLANE",
                            TrackKind::Ship => "SHIP",
                            TrackKind::Satellite => "SATELLITE",
                        };
                        format!("NO {what} CALLED {} ON THE GLOBE NOW", up(name))
                    }
                }
            }
            Action::StopTracking => {
                self.untrack();
                label
            }
            Action::ShowAlerts => {
                self.open_dossiers();
                label
            }
            Action::ShowDossier { event } => {
                let q = event.trim().trim_matches(['[', ']']).to_lowercase();
                let Some(d) = self.data.as_ref() else { return "THE LIVE DATA HASN'T ARRIVED YET".into() };
                if let Some(i) = d.dossiers.iter().position(|x| x.id.to_lowercase() == q || x.title.to_lowercase().contains(&q)) {
                    self.open_dossier(i);
                    return label;
                }
                let id = d
                    .events
                    .iter()
                    .find(|e| e.id.to_lowercase() == q)
                    .or_else(|| d.events.iter().find(|e| e.title.to_lowercase().contains(&q)))
                    .map(|e| e.id.clone());
                match id {
                    Some(id) => {
                        self.select(&id, true);
                        label
                    }
                    None => format!("NO EVENT MATCHING {} ON THE GLOBE", up(event)),
                }
            }
            Action::Search { query } => {
                let hits = crate::search::find(query, &self.countries, &self.states, &self.cities, 6);
                self.ui.search.set_value(query);
                self.ui.show_results(&hits);
                self.hits = hits;
                label
            }
            Action::SetTimeWindow { hours } => {
                let h = hours.clamp(0.0, MAX_HOURS);
                HOURS.with(|x| x.set(h));
                self.hash_dirty = true;
                label
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_time_window_moves_with_the_clock() {
        let hour = 3_600_000.0;
        assert!(super::inside(5.0 * hour, 6.0, 10.0 * hour));
        assert!(!super::inside(5.0 * hour, 6.0, 12.0 * hour), "two hours later it is out of the window");
    }
}
