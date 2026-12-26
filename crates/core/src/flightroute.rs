//! The usual route of an airline flight, by its callsign: which planes one may be asked for,
//! and whether a listed route fits where the plane is. The list itself is read by the server
//! (crates/server/src/flightroute.rs).

use crate::geo::distance_km;
use crate::model::Plane;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// An airport on a route.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Stop {
    /// The four-letter code the route list uses ("KJFK").
    pub code: String,
    /// The three-letter code on tickets ("JFK"); may be empty.
    pub iata: String,
    pub name: String,
    /// The town or city.
    pub place: String,
    /// [lat, lon], when the airport is in the list.
    pub at: Option<[f64; 2]>,
}

/// The server's answer for one callsign. No stops: the list doesn't have this flight.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct UsualRoute {
    pub cs: String,
    pub stops: Vec<Stop>,
}

/// Aircraft types airlines fly (ICAO type designators). Only these are ever asked for, so no
/// business jet, light plane or helicopter is, whatever its callsign, and neither is a plane
/// whose type the feed doesn't give. Sorted. Types also sold as business jets under the same
/// designator stay out where few airlines fly them (E135, B74S).
const AIRLINERS: &[&str] = &[
    "A19N", "A20N", "A21N", "A306", "A310", "A318", "A319", "A320", "A321", "A332", "A333", "A338", "A339", "A342", "A343", "A345", "A346",
    "A359", "A35K", "A388", "AJ27", "AT43", "AT45", "AT46", "AT72", "AT75", "AT76", "B37M", "B38M", "B39M", "B712", "B733", "B734", "B735",
    "B736", "B737", "B738", "B739", "B744", "B748", "B752", "B753", "B762", "B763", "B764", "B772", "B773", "B77L", "B77W", "B788", "B789",
    "B78X", "BCS1", "BCS3", "C919", "CRJ2", "CRJ7", "CRJ9", "CRJX", "DH8A", "DH8B", "DH8C", "DH8D", "E145", "E170", "E190", "E195", "E290",
    "E295", "E45X", "E75L", "E75S", "MD11", "MD82", "MD83", "MD87", "MD88", "MD90", "SB20", "SF34", "SU95",
];

/// Codes never asked for even on an airliner type. Each is listed with its operator in the FAA's
/// order JO 7340.2, Contractions, chapter 3 (www.faa.gov/air_traffic/publications/atpubs/CNT/3-3.HTM),
/// as the FAA's pages gave them in late 2026. It is a second lock: that order doesn't say which operators are private,
/// so the list can't be complete, and the types above are what keeps private planes out.
const NEVER: &[&str] = &[
    // Shared, managed and charter jets: Clay Lacy, Cobalt Air, NetJets, Executive Jet Management,
    // Jet Linx, Flexjet, NetJets Europe, Sunset Aviation, VistaJet, XOJET.
    "CLY", "CNS", "EJA", "EJM", "JTL", "LXJ", "NJE", "TWY", "VJT", "XOJ",
    // Flight planning and tracking firms' own callsigns, not an airline's: FltPlan, FlightAware.
    "DCM", "FWR",
    // Air forces and military transport: Canada, France (two), US Navy, US Air Mobility Command,
    // Russia, UK (two), Jordan, Malaysia, Romania, Saudi Arabia.
    "CFC", "CTM", "FAF", "CNV", "RCH", "RFF", "RFR", "RRR", "RJZ", "RMF", "ROF", "RSF",
];

/// The airline part of an airline callsign ("DAL" of "DAL123"): three letters, then a flight
/// number that starts with a digit. A registration used as a callsign ("N123AB", "GABCD") never fits.
pub fn airline(cs: &str) -> Option<&str> {
    let b = cs.as_bytes();
    let fits = (4..=8).contains(&b.len())
        && b[..3].iter().all(u8::is_ascii_uppercase)
        && b[3].is_ascii_digit()
        && b[4..].iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    fits.then(|| &cs[..3]).filter(|a| !NEVER.contains(a))
}

/// The callsign to ask a route for, or nothing for a plane that is not plainly an airline's: one
/// flagged as military, one of a type airlines don't fly (or of no known type), one flying under
/// its own registration or a code above.
pub fn asked_for(p: &Plane) -> Option<&str> {
    let liner = AIRLINERS.contains(&p.typ.as_str());
    let own: String = p.country.chars().filter(char::is_ascii_alphanumeric).collect();
    (!p.mil && liner && !own.eq_ignore_ascii_case(&p.cs) && airline(&p.cs).is_some()).then_some(p.cs.as_str())
}

impl Stop {
    /// "JFK", or the long code when there is no short one.
    pub fn short(&self) -> &str {
        if self.iata.is_empty() {
            &self.code
        } else {
            &self.iata
        }
    }

    /// "New York (JFK)".
    pub fn words(&self) -> String {
        match (self.place.is_empty(), self.name.is_empty()) {
            (false, _) => format!("{} ({})", self.place, self.short()),
            (true, false) => format!("{} ({})", self.name, self.short()),
            _ => self.short().to_string(),
        }
    }
}

impl UsualRoute {
    /// "New York (JFK) → London (LHR)".
    pub fn words(&self) -> String {
        self.stops.iter().map(Stop::words).collect::<Vec<_>>().join(" → ")
    }

    /// The legs whose two airports both have a place. One flown there and back comes once.
    pub fn legs(&self) -> Vec<([f64; 2], [f64; 2])> {
        let mut out: Vec<([f64; 2], [f64; 2])> = vec![];
        for w in self.stops.windows(2) {
            if let (Some(a), Some(b)) = (w[0].at, w[1].at) {
                if a != b && !out.contains(&(a, b)) && !out.contains(&(b, a)) {
                    out.push((a, b));
                }
            }
        }
        out
    }

    /// Whether a plane here could be flying it: not much of a detour from one of its legs.
    /// Airlines give numbers to other routes, and the list is not always up to date.
    pub fn fits(&self, lat: f64, lon: f64) -> bool {
        self.legs().iter().any(|(a, b)| {
            let leg = distance_km(a[0], a[1], b[0], b[1]);
            distance_km(a[0], a[1], lat, lon) + distance_km(lat, lon, b[0], b[1]) <= leg * 1.2 + 200.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(cs: &str) -> Plane {
        Plane { cs: cs.into(), typ: "B738".into(), country: "N301DV".into(), ..Default::default() }
    }

    #[test]
    fn only_airline_callsigns_are_asked_for() {
        for (cs, code) in [("DAL123", "DAL"), ("BAW101P", "BAW"), ("UAE1", "UAE"), ("RYR4KG", "RYR")] {
            assert_eq!(airline(cs), Some(code), "{cs}");
        }
        // Registrations flown as callsigns, letters only, lower case, too short or too long.
        for cs in ["N123AB", "GABCD", "DEABC", "CFABC", "HL7777", "JA123A", "B1234", "DAL", "DALX1", "dal123", "DAL123456", "", "ÉÉ12"] {
            assert_eq!(airline(cs), None, "{cs}");
        }
        assert_eq!(airline("EJA412"), None, "a shared private jet");
        assert_eq!(airline("DCM1234"), None, "a callsign that hides a private owner");
        assert_eq!(asked_for(&plane("DAL123")), Some("DAL123"));
        assert_eq!(asked_for(&Plane { mil: true, ..plane("RCH123") }), None);
        assert_eq!(asked_for(&plane("RCH123")), None, "a military code the feed did not flag");
        // Business jets, a light plane, a helicopter, a tanker, and a type the feed doesn't give:
        // never, under a callsign no list knows.
        for typ in ["C56X", "C68A", "CL35", "GLF6", "GLEX", "E55P", "E35L", "PC12", "C172", "EC35", "K35R", ""] {
            assert_eq!(asked_for(&Plane { typ: typ.into(), ..plane("ZZZ123") }), None, "{typ}");
        }
        assert_eq!(asked_for(&plane("ZZZ123")), Some("ZZZ123"));
        assert_eq!(asked_for(&Plane { country: "ABC-123".into(), ..plane("ABC123") }), None, "its own registration");
    }

    fn stop(code: &str, iata: &str, place: &str, at: [f64; 2]) -> Stop {
        Stop { code: code.into(), iata: iata.into(), place: place.into(), at: Some(at), ..Default::default() }
    }

    #[test]
    fn a_route_in_words_and_on_the_map() {
        let jfk = stop("KJFK", "JFK", "New York", [40.6392, -73.7639]);
        let lhr = stop("EGLL", "LHR", "London", [51.4775, -0.4614]);
        let r = UsualRoute { cs: "DAL1".into(), stops: vec![jfk.clone(), lhr.clone()] };
        assert_eq!(r.words(), "New York (JFK) → London (LHR)");
        assert_eq!(r.legs().len(), 1);
        assert!(r.fits(40.7, -73.8) && r.fits(53.0, -35.0) && r.fits(51.5, -0.5), "at both ends and over the Atlantic");
        assert!(!r.fits(33.9, -118.4), "Los Angeles is nowhere near it");
        let back = UsualRoute { cs: "DAL2".into(), stops: vec![jfk.clone(), lhr, jfk] };
        assert_eq!(back.legs().len(), 1, "there and back is one line");
        let bare = UsualRoute { cs: "X".into(), stops: vec![Stop { code: "XXXX".into(), ..Default::default() }; 2] };
        assert_eq!((bare.words().as_str(), bare.legs().len(), bare.fits(0.0, 0.0)), ("XXXX → XXXX", 0, false));
    }
}
