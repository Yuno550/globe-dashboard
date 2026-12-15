//! Finds where a headline happens, so it can be pinned on the globe.
//! Cities beat countries, and a place in the title beats one in the summary.

use crate::countries::COUNTRIES;

/// Big cities and regions headlines often name: (name, lat, lon, other names).
const CITIES: &[(&str, f64, f64, &[&str])] = &[
    ("New York", 40.71, -74.01, &["NYC", "Manhattan", "Brooklyn", "Queens"]),
    ("Washington", 38.9, -77.04, &["White House", "Capitol Hill", "Pentagon"]),
    ("Los Angeles", 34.05, -118.24, &[]),
    ("Chicago", 41.88, -87.63, &[]),
    ("Houston", 29.76, -95.37, &[]),
    ("Miami", 25.76, -80.19, &[]),
    ("San Francisco", 37.77, -122.42, &["Silicon Valley"]),
    ("Seattle", 47.61, -122.33, &[]),
    ("Toronto", 43.65, -79.38, &[]),
    ("Mexico City", 19.43, -99.13, &[]),
    ("Havana", 23.11, -82.37, &[]),
    ("Bogota", 4.71, -74.07, &["Bogotá"]),
    ("Caracas", 10.48, -66.9, &[]),
    ("Lima", -12.05, -77.04, &[]),
    ("Sao Paulo", -23.55, -46.63, &["São Paulo"]),
    ("Rio de Janeiro", -22.91, -43.17, &["Rio"]),
    ("Buenos Aires", -34.6, -58.38, &[]),
    ("Santiago", -33.45, -70.67, &[]),
    ("London", 51.51, -0.13, &["Downing Street", "Westminster"]),
    ("Paris", 48.86, 2.35, &[]),
    ("Berlin", 52.52, 13.4, &[]),
    ("Brussels", 50.85, 4.35, &["EU", "European Union", "European Commission"]),
    ("Madrid", 40.42, -3.7, &[]),
    ("Rome", 41.9, 12.5, &["Vatican", "Pope"]),
    ("Geneva", 46.2, 6.14, &[]),
    ("The Hague", 52.08, 4.3, &["ICC", "ICJ"]),
    ("Kyiv", 50.45, 30.52, &["Kiev"]),
    ("Kharkiv", 49.99, 36.23, &[]),
    ("Odesa", 46.48, 30.72, &["Odessa"]),
    ("Moscow", 55.76, 37.62, &["Kremlin"]),
    ("Istanbul", 41.01, 28.98, &[]),
    ("Gaza", 31.5, 34.47, &["Gaza Strip", "Rafah", "Khan Younis"]),
    ("West Bank", 31.95, 35.3, &["Ramallah", "Jenin"]),
    ("Jerusalem", 31.77, 35.21, &[]),
    ("Tel Aviv", 32.09, 34.78, &[]),
    ("Beirut", 33.89, 35.5, &[]),
    ("Damascus", 33.51, 36.29, &[]),
    ("Baghdad", 33.31, 44.36, &[]),
    ("Tehran", 35.69, 51.39, &[]),
    ("Riyadh", 24.71, 46.68, &[]),
    ("Dubai", 25.2, 55.27, &[]),
    ("Doha", 25.29, 51.53, &[]),
    ("Cairo", 30.04, 31.24, &[]),
    ("Khartoum", 15.5, 32.56, &["Darfur", "El Fasher"]),
    ("Lagos", 6.52, 3.38, &[]),
    ("Nairobi", -1.29, 36.82, &[]),
    ("Addis Ababa", 9.03, 38.74, &[]),
    ("Kinshasa", -4.44, 15.27, &[]),
    ("Goma", -1.68, 29.22, &[]),
    ("Johannesburg", -26.2, 28.05, &[]),
    ("Cape Town", -33.92, 18.42, &[]),
    ("Karachi", 24.86, 67.0, &[]),
    ("Islamabad", 33.68, 73.05, &[]),
    ("Kabul", 34.56, 69.21, &[]),
    ("Delhi", 28.61, 77.21, &["New Delhi"]),
    ("Mumbai", 19.08, 72.88, &[]),
    ("Dhaka", 23.81, 90.41, &[]),
    ("Kathmandu", 27.72, 85.32, &[]),
    ("Beijing", 39.9, 116.4, &[]),
    ("Shanghai", 31.23, 121.47, &[]),
    ("Hong Kong", 22.32, 114.17, &[]),
    ("Taipei", 25.03, 121.57, &[]),
    ("Seoul", 37.57, 126.98, &[]),
    ("Pyongyang", 39.04, 125.76, &[]),
    ("Tokyo", 35.68, 139.69, &[]),
    ("Manila", 14.6, 120.98, &[]),
    ("Bangkok", 13.76, 100.5, &[]),
    ("Hanoi", 21.03, 105.85, &[]),
    ("Jakarta", -6.21, 106.85, &[]),
    ("Singapore", 1.35, 103.82, &[]),
    ("Sydney", -33.87, 151.21, &[]),
    ("Melbourne", -37.81, 144.96, &[]),
    ("Auckland", -36.85, 174.76, &[]),
    ("Antarctica", -78.0, 20.0, &["Antarctic", "South Pole"]),
    ("Arctic", 80.0, 0.0, &["North Pole"]),
    ("Greenland", 72.0, -40.0, &[]),
    ("Hawaii", 20.8, -156.33, &["Honolulu"]),
    ("Alaska", 64.2, -149.49, &[]),
    ("California", 36.78, -119.42, &[]),
    ("Texas", 31.97, -99.9, &[]),
    ("Florida", 27.66, -81.52, &[]),
];

/// Words like "Ukrainian" point at a country too.
const DEMONYMS: &[(&str, &str)] = &[
    ("American", "United States of America"),
    ("Ukrainian", "Ukraine"),
    ("Russian", "Russia"),
    ("Israeli", "Israel"),
    ("Palestinian", "Palestine"),
    ("Chinese", "China"),
    ("Japanese", "Japan"),
    ("Korean", "South Korea"),
    ("North Korean", "North Korea"),
    ("Indian", "India"),
    ("Pakistani", "Pakistan"),
    ("Iranian", "Iran"),
    ("Iraqi", "Iraq"),
    ("Syrian", "Syria"),
    ("Lebanese", "Lebanon"),
    ("Egyptian", "Egypt"),
    ("Saudi", "Saudi Arabia"),
    ("Sudanese", "Sudan"),
    ("Nigerian", "Nigeria"),
    ("Kenyan", "Kenya"),
    ("Ethiopian", "Ethiopia"),
    ("British", "United Kingdom"),
    ("French", "France"),
    ("German", "Germany"),
    ("Italian", "Italy"),
    ("Spanish", "Spain"),
    ("Polish", "Poland"),
    ("Greek", "Greece"),
    ("Canadian", "Canada"),
    ("Mexican", "Mexico"),
    ("Brazilian", "Brazil"),
    ("Argentine", "Argentina"),
    ("Colombian", "Colombia"),
    ("Venezuelan", "Venezuela"),
    ("Australian", "Australia"),
    ("Afghan", "Afghanistan"),
    ("Bangladeshi", "Bangladesh"),
    ("Filipino", "Philippines"),
    ("Indonesian", "Indonesia"),
    ("Vietnamese", "Vietnam"),
    ("Thai", "Thailand"),
    ("Taiwanese", "Taiwan"),
    ("Haitian", "Haiti"),
    ("Cuban", "Cuba"),
    ("Congolese", "Dem. Rep. Congo"),
    ("Somali", "Somalia"),
];

/// Country names that match ordinary words, and short forms headlines use.
const ALIASES: &[(&str, &[&str])] = &[
    ("United States of America", &["US", "U.S.", "USA", "United States"]),
    ("United Kingdom", &["UK", "U.K.", "Britain", "England", "Scotland", "Wales"]),
    ("Dem. Rep. Congo", &["DR Congo", "DRC", "Democratic Republic of the Congo"]),
    ("Central African Rep.", &["Central African Republic"]),
    ("Bosnia and Herz.", &["Bosnia"]),
    ("Dominican Rep.", &["Dominican Republic"]),
    ("S. Sudan", &["South Sudan"]),
    ("W. Sahara", &["Western Sahara"]),
    ("Côte d'Ivoire", &["Ivory Coast"]),
    ("Czechia", &["Czech Republic"]),
    ("North Korea", &["N Korea", "N. Korea"]),
    ("South Korea", &["S Korea", "S. Korea"]),
];

/// Names that are also common words or US states: (country, words that count,
/// words anywhere in the line that mean it isn't the country).
const CAREFUL: &[(&str, &[&str], &[&str])] = &[
    ("Chad", &["Chad", "Chadian"], &[]),
    ("Georgia", &["Georgia", "Tbilisi"], &["Atlanta", "Savannah", "governor", "GOP", "Senate", "Bulldogs", "Falcons", "Braves"]),
    ("Jordan", &["Jordan", "Jordanian"], &[]),
    ("Niger", &["Niger"], &[]),
    ("Guinea", &["Guinea"], &[]),
    ("Turkey", &["Turkey", "Türkiye", "Turkish", "Ankara"], &["Thanksgiving", "dinner", "roast", "recipe"]),
    ("Mali", &["Mali", "Malian"], &[]),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// city or country
    pub kind: &'static str,
}

struct Entry {
    name: String,
    lat: f64,
    lon: f64,
    kind: &'static str,
    words: Vec<String>,
    unless: Vec<String>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// First byte position of `word` in `text` as a whole word (case matters).
fn find_word(text: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = text[from..].find(word) {
        let start = from + i;
        let end = start + word.len();
        let before = text[..start].chars().next_back().map_or(true, |c| !is_word_char(c));
        let after = text[end..].chars().next().map_or(true, |c| !is_word_char(c));
        if before && after {
            return Some(start);
        }
        from = start + word.chars().next().map_or(1, |c| c.len_utf8());
    }
    None
}

fn entries() -> Vec<Entry> {
    let mut out = Vec::new();
    for (name, lat, lon, aliases) in CITIES {
        let mut words = vec![name.to_string()];
        words.extend(aliases.iter().map(|a| a.to_string()));
        out.push(Entry { name: name.to_string(), lat: *lat, lon: *lon, kind: "city", words, unless: vec![] });
    }
    for (name, names, lat, lon) in COUNTRIES {
        if let Some((_, words, unless)) = CAREFUL.iter().find(|c| c.0 == *name) {
            out.push(Entry {
                name: name.to_string(),
                lat: *lat,
                lon: *lon,
                kind: "country",
                words: words.iter().map(|w| w.to_string()).collect(),
                unless: unless.iter().map(|w| w.to_string()).collect(),
            });
            continue;
        }
        let mut words: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        if let Some((_, extra)) = ALIASES.iter().find(|a| a.0 == *name) {
            words.extend(extra.iter().map(|a| a.to_string()));
        }
        words.extend(DEMONYMS.iter().filter(|d| d.1 == *name).map(|d| d.0.to_string()));
        words.retain(|w| !CAREFUL.iter().any(|c| c.0 == w));
        if words.is_empty() {
            continue;
        }
        let shown = if *name == "United States of America" { "United States" } else { name };
        out.push(Entry { name: shown.to_string(), lat: *lat, lon: *lon, kind: "country", words, unless: vec![] });
    }
    out
}

/// Builds the lookup once; reuse it for a whole batch of headlines.
pub struct Finder {
    entries: Vec<Entry>,
}

impl Default for Finder {
    fn default() -> Self {
        Self::new()
    }
}

impl Finder {
    pub fn new() -> Self {
        Self { entries: entries() }
    }

    pub fn find(&self, title: &str, summary: &str) -> Option<Place> {
        for text in [title, summary] {
            let mut best: Option<(usize, &Entry)> = None;
            for e in &self.entries {
                if e.unless.iter().any(|u| find_word(text, u).is_some()) {
                    continue;
                }
                let Some(at) = e.words.iter().filter_map(|w| find_word(text, w)).min() else { continue };
                let rank = if e.kind == "city" { 0 } else { 1_000_000 } + at;
                if best.map_or(true, |(r, _)| rank < r) {
                    best = Some((rank, e));
                }
            }
            if let Some((_, e)) = best {
                return Some(Place { name: e.name.clone(), lat: e.lat, lon: e.lon, kind: e.kind });
            }
        }
        None
    }
}

/// Spreads pins that land on the same spot so they don't hide each other.
pub fn jitter(lat: f64, lon: f64, seed: u64) -> (f64, f64) {
    let a = ((seed * 9301 + 49297) % 233_280) as f64 / 233_280.0;
    let b = ((seed * 4649 + 7919) % 104_729) as f64 / 104_729.0;
    (lat + (a - 0.5) * 2.4, lon + (b - 0.5) * 2.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cities_beat_countries() {
        let f = Finder::new();
        assert_eq!(f.find("Ukrainian drones hit Moscow", "").unwrap().name, "Moscow");
        assert_eq!(f.find("Floods sweep across Pakistan", "").unwrap().name, "Pakistan");
        assert_eq!(f.find("US and UK agree trade terms", "").unwrap().name, "United States");
        assert_eq!(f.find("Talks stall", "Leaders met in Nairobi on Monday").unwrap().name, "Nairobi");
        assert!(f.find("Markets rise on hopes", "").is_none());
    }

    #[test]
    fn careful_names() {
        let f = Finder::new();
        assert_eq!(f.find("Protests in Tbilisi as Georgia votes", "").unwrap().name, "Georgia");
        assert!(f.find("Georgia governor signs bill in Atlanta", "").map_or(true, |p| p.name != "Georgia"));
        assert!(f.find("Best Thanksgiving turkey recipe", "").is_none());
        assert_eq!(f.find("Turkish strikes in Syria", "").unwrap().name, "Turkey");
        assert_eq!(f.find("North Korean leader visits", "").unwrap().name, "North Korea");
        assert!(f.find("Nigeria election", "").map_or(false, |p| p.name == "Nigeria"));
    }

    #[test]
    fn jitter_stays_close() {
        let (la, lo) = jitter(10.0, 20.0, 12345);
        assert!((la - 10.0).abs() <= 1.2 && (lo - 20.0).abs() <= 1.2);
    }
}
