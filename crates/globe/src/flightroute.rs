//! The usual route on an airline plane's card, and its line on the globe. Asked of our own
//! server once per flight, when the card opens. Never for a private or military plane
//! (globe_core::flightroute says which planes count as an airline's).

use crate::render::{overlaps, Painter, MONO};
use crate::theme::{self, pick};
use crate::ui::Inspect;
use crate::{net, now, APP};
use globe_core::flightroute::{asked_for, UsualRoute};
use globe_core::geo::{distance_km, great_circle, to_vec, Vec3};
use globe_core::model::Plane;
use std::cell::RefCell;
use std::collections::HashMap;

/// A flight that couldn't be looked up is asked for again when its card opens this much later.
const RETRY_MS: f64 = 30_000.0;

enum Got {
    Asking,
    /// The route, and its legs as lines to draw.
    Route(UsualRoute, Vec<Vec<Vec3>>),
    NotListed,
    /// Switched off on the server, a recording is playing, or the server won't look this plane up:
    /// nothing is said about routes.
    Off,
    Failed(f64),
}

thread_local! {
    /// Answers by callsign.
    static KNOWN: RefCell<HashMap<String, Got>> = RefCell::new(HashMap::new());
}

/// Reads the server's answer.
fn read(answer: Result<(u16, String), String>, t: f64) -> Got {
    match answer {
        Ok((200, body)) => match serde_json::from_str::<UsualRoute>(&body) {
            Ok(r) if r.stops.is_empty() => Got::NotListed,
            Ok(r) => {
                let line = |(a, b): ([f64; 2], [f64; 2])| -> Vec<Vec3> {
                    let steps = (distance_km(a[0], a[1], b[0], b[1]) / 100.0).ceil().clamp(8.0, 160.0) as usize;
                    great_circle((a[0], a[1]), (b[0], b[1]), steps).into_iter().map(|p| to_vec(p.0, p.1)).collect()
                };
                let lines = r.legs().into_iter().map(line).collect();
                Got::Route(r, lines)
            }
            Err(_) => Got::Failed(t),
        },
        Ok((404, _)) => Got::Off,
        _ => Got::Failed(t),
    }
}

/// A plane's card was opened: looks its route up, once.
pub fn ask(pl: &Plane) {
    let Some(cs) = asked_for(pl).map(str::to_string) else { return };
    let start = KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        let due = match k.get(&cs) {
            None => true,
            Some(Got::Failed(t)) => now() - t > RETRY_MS,
            Some(_) => false,
        };
        if due {
            k.insert(cs.clone(), Got::Asking);
        }
        due
    });
    if !start {
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        let got = read(net::post(&format!("/api/flightroute?cs={cs}")).await, now());
        KNOWN.with(|k| k.borrow_mut().insert(cs.clone(), got));
        let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
        let mut a = app.borrow_mut();
        // Its card may have been closed meanwhile.
        if a.sel_plane.as_deref().and_then(|id| a.plane(id)).is_some_and(|p| p.cs == cs) {
            a.refresh_card();
        }
    });
}

/// Adds what is known of the route to the plane's card.
pub fn on_card(pl: &Plane, lat: f64, lon: f64, card: &mut Inspect) {
    let Some(cs) = asked_for(pl) else { return };
    KNOWN.with(|k| {
        if let Some(got) = k.borrow().get(cs) {
            write(got, lat, lon, card);
        }
    });
}

/// The same for the side panel, which stands in for the card: the route, and a line on where
/// it is from and what it is not.
pub fn for_panel(pl: &Plane, lat: f64, lon: f64) -> Option<(String, String)> {
    let mut card = Inspect::default();
    on_card(pl, lat, lon, &mut card);
    let (_, words) = card.fields.pop()?;
    let far = if card.note.contains(FAR) { "the plane is far from it, so it may be out of date; " } else { "" };
    let more = if card.prov.is_empty() { String::new() } else { format!(" · {CREDIT}, {far}not today's flight plan") };
    Some((words, more))
}

const CREDIT: &str = "Usual route: Virtual Radar Server standing data (CC0)";
const FAR: &str = "This plane is far from its flight number's usual route";

fn write(got: &Got, lat: f64, lon: f64, card: &mut Inspect) {
    let words = match got {
        Got::Off => return,
        Got::Asking => "LOOKING IT UP…".to_string(),
        Got::NotListed => "NOT LISTED FOR THIS FLIGHT".into(),
        Got::Failed(_) => "COULDN'T BE LOOKED UP NOW".into(),
        Got::Route(r, _) => r.words(),
    };
    card.fields.insert(0, ("USUAL ROUTE".into(), words));
    if let Got::Route(r, _) = got {
        card.note = format!(
            "{} {}",
            if r.legs().is_empty() || r.fits(lat, lon) {
                "The usual route is what this flight number normally flies, from a list plane watchers keep. It is not today's flight plan."
                    .to_string()
            } else {
                format!("{FAR}, so the list may be out of date and no line is drawn. It is not today's flight plan.")
            },
            card.note
        );
        card.prov = format!("{} · {CREDIT}", card.prov);
    }
}

/// Draws the open card's route: a dashed line along the globe, with a dot and a code at each airport.
pub fn draw(p: &Painter, pl: &Plane, lat: f64, lon: f64) {
    let Some(cs) = asked_for(pl) else { return };
    KNOWN.with(|k| {
        if let Some(Got::Route(r, lines)) = k.borrow().get(cs) {
            if r.fits(lat, lon) {
                p.usual_route(r, lines);
            }
        }
    });
}

impl Painter<'_> {
    fn usual_route(&self, r: &UsualRoute, lines: &[Vec<Vec3>]) {
        let c = self.ctx;
        let line = pick("rgba(255,200,120,0.95)", theme::ACCENT);
        let edge = pick("rgba(4,10,16,0.75)", "rgba(255,255,255,0.9)");
        c.begin_path();
        for l in lines {
            let mut pen = false;
            for v in l {
                let (x, y, z) = self.view.project(*v);
                if z <= 0.0 {
                    pen = false;
                } else if pen {
                    c.line_to(x, y);
                } else {
                    c.move_to(x, y);
                    pen = true;
                }
            }
        }
        c.set_line_join("round");
        c.set_stroke_style_str(edge);
        c.set_line_width(4.0);
        c.stroke();
        c.set_line_dash(&js_sys::Array::of2(&7.0.into(), &5.0.into())).ok();
        c.set_stroke_style_str(line);
        c.set_line_width(1.8);
        c.stroke();
        c.set_line_dash(&js_sys::Array::new()).ok();
        c.set_font(&format!("700 11px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        for (i, s) in r.stops.iter().enumerate() {
            let Some(at) = s.at.filter(|_| !r.stops[..i].iter().any(|o| o.code == s.code)) else { continue };
            let (x, y, z) = self.view.project(to_vec(at[0], at[1]));
            if z <= 0.0 {
                continue;
            }
            c.begin_path();
            c.arc(x, y, 4.0, 0.0, std::f64::consts::TAU).ok();
            c.set_fill_style_str(line);
            c.fill();
            c.set_stroke_style_str(edge);
            c.set_line_width(1.5);
            c.stroke();
            let w = c.measure_text(s.short()).map(|m| m.width()).unwrap_or(28.0);
            // Right of its dot, or left where another name or tag is.
            let spots = [[x + 7.0, y - 8.0, w + 4.0, 16.0], [x - 11.0 - w, y - 8.0, w + 4.0, 16.0]];
            let free = |b: &[f64; 4]| !self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&t| overlaps(t, *b));
            let Some(b) = spots.into_iter().find(free) else { continue };
            self.names.borrow_mut().push(b);
            self.halo(s.short(), b[0] + 2.0, y);
            c.set_fill_style_str(pick("#ffe2b0", theme::INK));
            c.fill_text(s.short(), b[0] + 2.0, y).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAL1: &str = r#"{"cs":"DAL1","stops":[{"code":"KJFK","iata":"JFK","name":"John F Kennedy International Airport","place":"New York","at":[40.6398,-73.7789]},{"code":"EGLL","iata":"LHR","name":"London Heathrow Airport","place":"London","at":[51.4706,-0.4619]}]}"#;

    fn card() -> Inspect {
        Inspect { note: "Between reports.".into(), prov: "adsb.lol · fetched 1m ago".into(), ..Default::default() }
    }

    #[test]
    fn the_card_says_usual_route() {
        let got = read(Ok((200, DAL1.into())), 5.0);
        let Got::Route(_, lines) = &got else { panic!("a route") };
        assert!(lines.len() == 1 && lines[0].len() > 50);
        let mut c = card();
        write(&got, 53.0, -30.0, &mut c);
        assert_eq!(c.fields[0], ("USUAL ROUTE".to_string(), "New York (JFK) → London (LHR)".to_string()));
        assert!(c.note.contains("not today's flight plan") && c.note.ends_with("Between reports."));
        assert!(c.prov.starts_with("adsb.lol") && c.prov.ends_with("standing data (CC0)"));
        let mut far = card();
        write(&got, -33.0, 151.0, &mut far);
        assert!(far.note.contains(FAR), "{}", far.note);
        let pl = Plane { cs: "DAL1".into(), typ: "B763".into(), ..Default::default() };
        assert!(for_panel(&pl, 53.0, -30.0).is_none(), "nothing before the card was opened");
        KNOWN.with(|k| k.borrow_mut().insert("DAL1".into(), got));
        let (words, more) = for_panel(&pl, 53.0, -30.0).unwrap();
        assert_eq!(words, "New York (JFK) → London (LHR)");
        assert!(more.ends_with("(CC0), not today's flight plan"), "{more}");
        assert!(for_panel(&pl, -33.0, 151.0).unwrap().1.contains("out of date"));
        assert!(for_panel(&Plane { mil: true, ..pl.clone() }, 53.0, -30.0).is_none());
        assert!(for_panel(&Plane { typ: "GLF6".into(), ..pl }, 53.0, -30.0).is_none(), "not on a business jet");
    }

    #[test]
    fn no_route_is_said_plainly() {
        let said = |a| {
            let mut c = card();
            write(&read(a, 5.0), 0.0, 0.0, &mut c);
            (c.fields.first().map(|f| f.1.clone()), c.prov == card().prov)
        };
        assert_eq!(said(Ok((200, r#"{"cs":"DAL2","stops":[]}"#.into()))), (Some("NOT LISTED FOR THIS FLIGHT".into()), true));
        assert_eq!(said(Ok((502, "x".into()))), (Some("COULDN'T BE LOOKED UP NOW".into()), true));
        assert_eq!(said(Ok((404, "off".into()))), (None, true), "switched off: the card is as it was");
    }
}
