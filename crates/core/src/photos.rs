//! Street-level photos (Panoramax): what the server passes to the page for one
//! picture, and which licenses may be shown. The credit is part of the picture:
//! an entry without an author or an open license never becomes a `StreetPhoto`.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// One street-level photo with everything its credit line needs.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct StreetPhoto {
    pub id: String,
    pub lat: f64,
    pub lon: f64,
    /// When it was taken (ms since 1970, 0 if not said).
    pub t: f64,
    /// The account that published it, as the source names it.
    pub author: String,
    /// Plain license name ("CC BY-SA 4.0").
    pub license: String,
    pub license_url: String,
    /// The Panoramax server that holds it ("OpenStreetMap France").
    pub host: String,
    /// The picture's own page, where it can be seen in full or reported.
    pub page: String,
    /// How far from the asked place, in metres.
    pub m: f64,
}

/// Name and address of a license that lets the picture be shown with credit.
/// Panoramax publishes under these two; anything else (some of its servers use a
/// non-commercial license) is not shown.
pub fn open_license(id: &str) -> Option<(&'static str, &'static str)> {
    match id {
        "CC-BY-SA-4.0" => Some(("CC BY-SA 4.0", "https://creativecommons.org/licenses/by-sa/4.0/")),
        "etalab-2.0" => Some(("Licence Ouverte 2.0", "https://alliance.numerique.gouv.fr/licence-ouverte-open-licence/")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_open_licenses() {
        assert_eq!(open_license("CC-BY-SA-4.0").unwrap().0, "CC BY-SA 4.0");
        assert_eq!(open_license("etalab-2.0").unwrap().0, "Licence Ouverte 2.0");
        for no in ["CC-BY-NC-SA-4.0", "proprietary", "", "cc-by-sa"] {
            assert_eq!(open_license(no), None, "{no}");
        }
    }
}
