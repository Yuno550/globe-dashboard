//! KML and GPX files the person opens: pins, lines and areas out of a file from their own
//! device. Read here on the page and sent nowhere.
//!
//! The XML reader knows only what these files need. It refuses a document type (the part of
//! XML that can define words that grow without end, or point at other files), follows no
//! link, and stops at tags nested deeper than any real file has.

use crate::draw::Kind;
use globe_core::geo::{distance_km, wrap_lon};

const MAX_TEXT: usize = 6 * 1024 * 1024;
const MAX_DEPTH: usize = 100;
/// A recorded track can hold tens of thousands of points; more than this only slows the globe.
const LINE_POINTS: usize = 2000;
const NAME_CHARS: usize = 200;
/// Far more than there is room for on the globe; what comes after isn't kept in memory.
const MAX_ITEMS: usize = 5000;

const BROKEN: &str = "THAT FILE IS BROKEN OR CUT SHORT";
const OTHER: &str = "THAT FILE ISN'T GEOJSON, KML OR GPX";

type Pt = (f64, f64);

pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// Latitude and longitude.
    pub pts: Vec<Pt>,
}

#[derive(Default)]
pub struct Found {
    pub items: Vec<Item>,
    /// Things that couldn't be read, or that these drawings have no place for.
    pub skipped: usize,
    /// Holes in areas, which the drawings don't keep.
    pub holes: usize,
    /// Lines with some of their points left out.
    pub thinned: usize,
}

/// Whether a file is XML rather than GeoJSON.
pub fn is_xml(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').trim_start().starts_with('<')
}

/// A KMZ is a zip with the KML inside; read as text it still starts with the zip's mark.
pub fn is_zip(text: &str) -> bool {
    text.starts_with("PK\u{3}\u{4}")
}

enum Token<'a> {
    /// A tag's name without its prefix, and what else it says.
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(String),
}

struct Xml<'a> {
    rest: &'a str,
    stack: Vec<&'a str>,
    /// The tag just read was `<a/>`: its end comes next.
    shut: bool,
}

/// "gx:Track" is "Track".
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The five words XML has of its own and numbered characters; anything else is left out.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        // The longest real one is "#1114111;".
        let word = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'#').count();
        let Some(end) = Some(word).filter(|n| *n < 10 && rest[*n..].starts_with(';')) else {
            out.push('&');
            continue;
        };
        let word = &rest[..end];
        let number = |n: &str| n.strip_prefix('x').map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
        out.extend(match word {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => word.strip_prefix('#').and_then(number).and_then(char::from_u32),
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

impl<'a> Xml<'a> {
    /// What is before `end`; goes on after it.
    fn upto(&mut self, end: &str) -> Result<&'a str, &'static str> {
        let i = self.rest.find(end).ok_or(BROKEN)?;
        let got = &self.rest[..i];
        self.rest = &self.rest[i + end.len()..];
        Ok(got)
    }

    fn next(&mut self) -> Result<Option<Token<'a>>, &'static str> {
        if std::mem::take(&mut self.shut) {
            return Ok(self.stack.pop().map(Token::Close));
        }
        loop {
            if self.rest.is_empty() {
                return if self.stack.is_empty() { Ok(None) } else { Err(BROKEN) };
            }
            let Some(tag) = self.rest.strip_prefix('<') else {
                let end = self.rest.find('<').unwrap_or(self.rest.len());
                let (text, rest) = self.rest.split_at(end);
                self.rest = rest;
                return Ok(Some(Token::Text(decode(text))));
            };
            self.rest = tag;
            if let Some(r) = tag.strip_prefix("![CDATA[") {
                self.rest = r;
                return Ok(Some(Token::Text(self.upto("]]>")?.to_string())));
            }
            if let Some(r) = tag.strip_prefix("!--") {
                self.rest = r;
                self.upto("-->")?;
                continue;
            }
            if tag.starts_with('?') {
                self.upto("?>")?;
                continue;
            }
            if tag.starts_with('!') {
                return Err("THAT FILE HAS A DOCUMENT TYPE IN IT, WHICH THIS PAGE DOESN'T READ");
            }
            if let Some(r) = tag.strip_prefix('/') {
                self.rest = r;
                let name = local(self.upto(">")?.trim());
                return if self.stack.pop() == Some(name) { Ok(Some(Token::Close(name))) } else { Err(BROKEN) };
            }
            // A ">" inside quotes doesn't end the tag.
            let mut quote = None;
            let end = tag.bytes().position(|b| {
                match quote {
                    Some(q) if q == b => quote = None,
                    None if b == b'"' || b == b'\'' => quote = Some(b),
                    None => return b == b'>',
                    _ => {}
                }
                false
            });
            let end = end.ok_or(BROKEN)?;
            let body = &tag[..end];
            self.rest = &tag[end + 1..];
            self.shut = body.ends_with('/');
            let body = body.strip_suffix('/').unwrap_or(body);
            let (name, more) = body.split_at(body.find(char::is_whitespace).unwrap_or(body.len()));
            let name = local(name);
            if name.is_empty() || self.stack.len() >= MAX_DEPTH {
                return Err(BROKEN);
            }
            self.stack.push(name);
            return Ok(Some(Token::Open(name, more)));
        }
    }
}

/// One value out of a tag: lat in `lat="1" lon='2'`.
fn attr<'a>(all: &'a str, want: &str) -> Option<&'a str> {
    let mut rest = all;
    loop {
        let (name, r) = rest.split_once('=')?;
        let r = r.trim_start();
        let q = r.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, r) = r[1..].split_once(q)?;
        if name.trim() == want {
            return Some(value);
        }
        rest = r;
    }
}

fn place(lat: Option<&str>, lon: Option<&str>) -> Option<Pt> {
    let n = |s: Option<&str>| s?.trim().parse::<f64>().ok();
    let (lat, lon) = (n(lat)?, n(lon)?);
    ((-90.0..=90.0).contains(&lat) && (-360.0..=360.0).contains(&lon)).then(|| (lat, if lon.abs() <= 180.0 { lon } else { wrap_lon(lon) }))
}

/// KML's "lon,lat,height lon,lat,height". Some programs put a space after the commas.
fn tuples(text: &str) -> Option<Vec<Pt>> {
    let mut words: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        match words.last_mut() {
            Some(l) if l.ends_with(',') || w.starts_with(',') => l.push_str(w),
            _ => words.push(w.into()),
        }
    }
    let one = |w: &String| {
        let mut p = w.split(',');
        let lon = p.next();
        place(p.next(), lon)
    };
    words.iter().map(one).collect::<Option<Vec<_>>>().filter(|v| !v.is_empty())
}

/// Leaves out points closer together than a few metres, then more, until the line is short enough.
fn thin(pts: Vec<Pt>) -> (Vec<Pt>, bool) {
    if pts.len() <= LINE_POINTS {
        return (pts, false);
    }
    let last = pts[pts.len() - 1];
    // Starting near the gap that will be needed, a line that jumps about takes a few rounds, not dozens.
    let long: f64 = pts.windows(2).map(|w| distance_km(w[0].0, w[0].1, w[1].0, w[1].1)).sum();
    let mut out = pts;
    let mut gap = (long / (4 * LINE_POINTS) as f64).max(0.005);
    while out.len() > LINE_POINTS {
        let mut at = out[0];
        let mut first = true;
        out.retain(|p| {
            let keep = std::mem::take(&mut first) || distance_km(at.0, at.1, p.0, p.1) >= gap;
            if keep {
                at = *p;
            }
            keep
        });
        gap *= 1.5;
    }
    if out.last() != Some(&last) {
        out.push(last);
    }
    (out, true)
}

/// One feature being read: a KML placemark, or a GPX waypoint, route or track.
#[derive(Default)]
struct Feature {
    name: String,
    parts: Vec<(Kind, Vec<Pt>)>,
    /// Points of the line being read; None after one that is no place on Earth.
    line: Option<Vec<Pt>>,
}

impl Found {
    fn part(&mut self, f: &mut Feature, kind: Kind, pts: Option<Vec<Pt>>) {
        match pts {
            Some(p) if !p.is_empty() && self.items.len() + f.parts.len() < MAX_ITEMS => {
                let (p, less) = if kind == Kind::Line { thin(p) } else { (p, false) };
                self.thinned += less as usize;
                f.parts.push((kind, p));
            }
            _ => self.skipped += 1,
        }
    }

    fn done(&mut self, f: Feature) {
        let name = f.name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.items.extend(f.parts.into_iter().map(|(kind, pts)| Item { kind, name: name.clone(), pts }));
    }
}

/// Reads a KML or GPX file.
pub fn read(text: &str) -> Result<Found, &'static str> {
    if text.len() > MAX_TEXT {
        return Err("THAT FILE IS TOO BIG TO IMPORT");
    }
    let mut x = Xml { rest: text.trim_start_matches('\u{feff}').trim(), stack: vec![], shut: false };
    let mut out = Found::default();
    let (mut kml, mut seen) = (false, false);
    let mut f = Feature::default();
    // The words inside the tag being read.
    let mut words = String::new();
    while let Some(t) = x.next()? {
        // The tag around the one just opened, or around the words.
        let up = |n: usize| x.stack.iter().rev().nth(n).copied().unwrap_or("");
        match t {
            Token::Open(name, more) => {
                words.clear();
                if !seen {
                    seen = true;
                    kml = match name {
                        "kml" => true,
                        "gpx" => false,
                        _ => return Err(OTHER),
                    };
                    continue;
                }
                match (kml, name) {
                    (true, "Placemark") | (false, "rte" | "trk") => f = Feature { line: Some(vec![]), ..Default::default() },
                    (true, "Track") | (false, "trkseg") => f.line = Some(vec![]),
                    (false, "wpt") => {
                        f = Feature::default();
                        out.part(&mut f, Kind::Pin, place(attr(more, "lat"), attr(more, "lon")).map(|p| vec![p]));
                    }
                    (false, "rtept" | "trkpt") => {
                        let p = place(attr(more, "lat"), attr(more, "lon"));
                        f.line = f.line.take().zip(p).map(|(mut l, p)| {
                            l.push(p);
                            l
                        });
                    }
                    // Pictures laid on the map and links to other files: said, never fetched.
                    (true, "NetworkLink" | "GroundOverlay" | "ScreenOverlay" | "PhotoOverlay" | "Model") => out.skipped += 1,
                    _ => {}
                }
            }
            Token::Text(t) => {
                match up(0) {
                    // A name can come in very many pieces, so its length is never counted again.
                    "name" if words.len() < 4 * NAME_CHARS => words.extend(t.chars().take(NAME_CHARS)),
                    "coordinates" | "coord" if kml => words.push_str(&t),
                    _ => {}
                }
            }
            Token::Close(name) => {
                // The closed tag is off the stack: up(0) is what holds it.
                match (kml, name, up(0)) {
                    (true, "name", "Placemark") | (false, "name", "wpt" | "rte" | "trk") => {
                        f.name = words.chars().take(NAME_CHARS).collect()
                    }
                    (true, "coordinates", "Point") => out.part(&mut f, Kind::Pin, tuples(&words).map(|p| p[..1].to_vec())),
                    (true, "coordinates", "LineString") => out.part(&mut f, Kind::Line, tuples(&words)),
                    (true, "coordinates", "LinearRing") if up(1) == "innerBoundaryIs" => out.holes += 1,
                    (true, "coordinates", "LinearRing") => out.part(&mut f, Kind::Area, tuples(&words)),
                    (true, "coord", "Track") => {
                        let mut w = words.split_whitespace();
                        let lon = w.next();
                        let p = place(w.next(), lon);
                        f.line = f.line.take().zip(p).map(|(mut l, p)| {
                            l.push(p);
                            l
                        });
                    }
                    (true, "Track", _) | (false, "trkseg" | "rte", _) => {
                        let line = f.line.take();
                        out.part(&mut f, Kind::Line, line);
                    }
                    _ => {}
                }
                if matches!((kml, name), (true, "Placemark") | (false, "wpt" | "rte" | "trk")) {
                    out.done(std::mem::take(&mut f));
                }
                words.clear();
            }
        }
    }
    if seen {
        Ok(out)
    } else {
        Err(OTHER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief(f: &Found) -> Vec<(Kind, &str, usize)> {
        f.items.iter().map(|i| (i.kind, i.name.as_str(), i.pts.len())).collect()
    }

    /// Laid out as Google's KML reference and Google Earth write it.
    const KML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:gx="http://www.google.com/kml/ext/2.2">
<Document><name>My places</name><Style id="a"><LineStyle><width>4</width></LineStyle></Style>
<!-- a <Placemark> in a comment is none -->
<Folder><name>Trip</name>
<Placemark><name>Fish &amp; chips &#8212; <![CDATA[<b>best</b>]]></name><description>x > y</description>
<LookAt><longitude>1</longitude></LookAt><Point><coordinates>-0.1276,51.5072,0</coordinates></Point></Placemark>
<Placemark><name>Walk</name><LineString><tessellate>1</tessellate><coordinates>
 8.0,46.5,0
 8.1,46.6,0 8.2, 46.7, 10
</coordinates></LineString></Placemark>
<Placemark><name>Lake</name><MultiGeometry><Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 4,0 4,4 0,4 0,0</coordinates></LinearRing></outerBoundaryIs>
<innerBoundaryIs><LinearRing><coordinates>1,1 2,1 2,2 1,1</coordinates></LinearRing></innerBoundaryIs></Polygon>
<Point><coordinates>2,2</coordinates></Point></MultiGeometry></Placemark>
<Placemark><name>Ride</name><gx:Track><when>2026-01-01T00:00:00Z</when><gx:coord>7 45 100</gx:coord><gx:coord>7.1 45.1 100</gx:coord></gx:Track></Placemark>
<Placemark><name>Nowhere</name><Point><coordinates>10,95</coordinates></Point></Placemark>
<NetworkLink><name>More</name><Link><href>https://example.org/more.kml</href></Link></NetworkLink>
</Folder></Document></kml>"#;

    #[test]
    fn kml_pins_lines_areas_and_tracks() {
        let f = read(KML).unwrap();
        let want = vec![
            (Kind::Pin, "Fish & chips — <b>best</b>", 1),
            (Kind::Line, "Walk", 3),
            (Kind::Area, "Lake", 5),
            (Kind::Pin, "Lake", 1),
            (Kind::Line, "Ride", 2),
        ];
        assert_eq!(brief(&f), want);
        assert_eq!((f.skipped, f.holes, f.thinned), (2, 1, 0), "the place off the Earth and the link");
        assert_eq!(f.items[0].pts, vec![(51.5072, -0.1276)], "longitude comes first in KML");
        assert_eq!(f.items[1].pts[2], (46.7, 8.2));
        assert_eq!(f.items[4].pts[1], (45.1, 7.1));
    }

    #[test]
    fn gpx_waypoints_routes_and_tracks() {
        let f = read(
            "\u{feff}<?xml version='1.0'?><gpx version=\"1.1\" creator=\"a > b\" xmlns=\"http://www.topografix.com/GPX/1/1\">
<metadata><name>File</name></metadata>
<wpt lat='46.57' lon='8.41'><ele>2429</ele><name>Pass</name></wpt><wpt lon=\"8.5\" lat=\"46.6\"/>
<rte><name>Plan</name><rtept lat=\"46.5\" lon=\"8.0\"><name>Start</name></rtept><rtept lat=\"46.6\" lon=\"8.1\"/></rte>
<trk><trkseg><trkpt lat=\"1\" lon=\"2\"><time>2026-01-01T00:00:00Z</time></trkpt><trkpt lat=\"1.1\" lon=\"2\"/></trkseg>
<trkseg><trkpt lat=\"3\" lon=\"4\"/><trkpt lat=\"3\" lon=\"x\"/><trkpt lat=\"3\" lon=\"5\"/></trkseg><name>Run</name></trk></gpx>",
        )
        .unwrap();
        assert_eq!(brief(&f), vec![(Kind::Pin, "Pass", 1), (Kind::Pin, "", 1), (Kind::Line, "Plan", 2), (Kind::Line, "Run", 2)]);
        assert_eq!((f.items[1].pts[0], f.skipped), ((46.6, 8.5), 1), "a track with a broken point is left out, not bent");
    }

    #[test]
    fn long_tracks_keep_their_ends_and_shape() {
        let pts: String = (0..30_000).map(|i| format!("<trkpt lat=\"{:.6}\" lon=\"8\"/>", 46.0 + i as f64 * 0.00001)).collect();
        let f = read(&format!("<gpx><trk><trkseg>{pts}</trkseg></trk></gpx>")).unwrap();
        let p = &f.items[0].pts;
        assert!((500..=LINE_POINTS + 1).contains(&p.len()) && f.thinned == 1, "{}", p.len());
        assert_eq!((p[0], p[p.len() - 1]), ((46.0, 8.0), (46.29999, 8.0)));
    }

    #[test]
    fn big_awkward_files_are_read_quickly() {
        // Each of these is near the size limit; work that grew with its square would take hours.
        let name = format!(
            "<kml><Placemark><name>{}{}</name><Point><coordinates>1,2</coordinates></Point></Placemark></kml>",
            "a".repeat(MAX_TEXT / 2),
            "b<!---->".repeat(MAX_TEXT / 17)
        );
        let f = read(&name).unwrap();
        assert_eq!((f.items.len(), f.items[0].name.len()), (1, NAME_CHARS));
        let attrs = format!("<gpx><wpt {} lat=\"1\" lon=\"2\"/></gpx>", "a=\"\" ".repeat(MAX_TEXT / 6));
        assert_eq!(read(&attrs).unwrap().items[0].pts, vec![(1.0, 2.0)]);
        // A line that jumps across the world and back at every point.
        let line =
            format!("<kml><Placemark><LineString><coordinates>{}</coordinates></LineString></Placemark></kml>", "1,1 9,9 ".repeat(200_000));
        assert!(read(&line).unwrap().items[0].pts.len() <= LINE_POINTS + 1);
        let pins = format!(
            "<kml><Placemark><name>P</name><MultiGeometry>{}</MultiGeometry></Placemark></kml>",
            "<Point><coordinates>1,1</coordinates></Point>".repeat(MAX_ITEMS + 7)
        );
        let f = read(&pins).unwrap();
        assert_eq!((f.items.len(), f.skipped), (MAX_ITEMS, 7));
    }

    #[test]
    fn traps_and_broken_files_are_refused() {
        let laughs = r#"<?xml version="1.0"?><!DOCTYPE kml [<!ENTITY a "ha"><!ENTITY b "&a;&a;&a;">]><kml><Placemark><name>&b;</name></Placemark></kml>"#;
        assert!(read(laughs).err().unwrap().contains("DOCUMENT TYPE"));
        assert!(read(r#"<!DOCTYPE gpx SYSTEM "file:///etc/passwd"><gpx/>"#).is_err());
        let deep = format!("<kml>{}{}</kml>", "<Folder>".repeat(200_000), "</Folder>".repeat(200_000));
        assert_eq!(read(&deep).err(), Some(BROKEN));
        for bad in [
            "<kml><Folder></kml>",
            "<kml><Placemark>",
            "<kml",
            "<kml a=\">",
            "<kml><!-- x",
            "</kml>",
            "<>",
            "<gpx></gpx",
            "<kml><![CDATA[x</kml>",
        ] {
            assert_eq!(read(bad).err(), Some(BROKEN), "{bad}");
        }
        for other in ["<html><body>hi</body></html>", "<svg/>", "", "just words"] {
            assert_eq!(read(other).err(), Some(OTHER), "{other}");
        }
        assert!(read("<kml/>").unwrap().items.is_empty() && read("<gpx></gpx>").unwrap().items.is_empty());
        assert_eq!(read(&"<".repeat(MAX_TEXT + 1)).err(), Some("THAT FILE IS TOO BIG TO IMPORT"));
        // An unknown word is left out, a lone & stays; cut anywhere, a file never stops the page.
        assert_eq!(decode("a&nope;b & c&#x41;&#0;&#xD800;&"), "ab & cA\0&");
        for (i, _) in KML.char_indices() {
            read(&KML[..i]).ok();
        }
    }

    #[test]
    fn tells_file_kinds_apart() {
        assert!(is_xml("\u{feff} <kml/>") && !is_xml(r#"{"type":"Feature"}"#));
        assert!(is_zip("PK\u{3}\u{4}rest") && !is_zip("<kml/>"));
    }
}
