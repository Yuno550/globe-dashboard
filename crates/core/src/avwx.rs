//! Airport weather reports (METAR) and areas pilots are warned about (SIGMET, G-AIRMET), as
//! the server sends them to the globe. The source is NOAA's Aviation Weather Center.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// One airport's latest weather report.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Metar {
    /// The station's four-letter code ("KJFK").
    pub id: String,
    /// "New York/JF Kennedy Intl"; may be empty.
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// When the weather was observed (ms).
    pub t: f64,
    /// VFR, MVFR, IFR or LIFR; empty when the report doesn't allow one.
    pub cat: String,
    /// Where the wind comes from, in degrees; none when it varies or is not given.
    pub dir: Option<f64>,
    pub kt: Option<f64>,
    pub gust: Option<f64>,
    /// Statute miles, as sent: "10+", "0.75".
    pub vis: String,
    pub temp_c: Option<f64>,
    pub dew_c: Option<f64>,
    pub in_hg: Option<f64>,
    /// The lowest broken or overcast cloud, in feet above the ground.
    pub ceiling_ft: Option<f64>,
    /// The report as sent.
    pub raw: String,
}

/// An area pilots are warned about.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct AirHazard {
    pub id: String,
    /// SIGMET or G-AIRMET.
    pub product: String,
    /// The source's own word for the hazard: TS, TURB-HI, ICE...
    pub hazard: String,
    /// How it is qualified: SEV, MOD, EMBD...
    pub qual: String,
    /// The region it was issued for; may be empty.
    pub region: String,
    /// Feet; none when not given.
    pub base_ft: Option<f64>,
    pub top_ft: Option<f64>,
    /// When it holds (ms). A G-AIRMET is a picture of one moment: both are that moment.
    pub from: f64,
    pub to: f64,
    /// The warning as sent; may be empty.
    pub raw: String,
    /// [lat, lon] around the area.
    pub ring: Vec<[f64; 2]>,
}

/// The server's answers: /api/avwx/metar and /api/avwx/avhaz fill one list each.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct AvWx {
    /// When the source was read (ms); 0 before that.
    pub at: f64,
    pub metars: Vec<Metar>,
    pub hazards: Vec<AirHazard>,
}

/// What a flight category means, from the limits the US weather service gives.
pub fn category_words(cat: &str) -> &'static str {
    match cat {
        "VFR" => "Good for flying by sight: clouds above 3,000 ft and more than 5 miles of visibility.",
        "MVFR" => "Marginal for flying by sight: clouds at 1,000 to 3,000 ft, or 3 to 5 miles of visibility.",
        "IFR" => "Pilots need instruments: clouds at 500 to 1,000 ft, or 1 to 3 miles of visibility.",
        "LIFR" => "Very low: clouds under 500 ft, or less than 1 mile of visibility.",
        _ => "This report doesn't give enough to work out a flight category.",
    }
}

/// The kinds of hazard that share a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Storm,
    Turbulence,
    Ice,
    Ash,
    Cloud,
    Wind,
    Other,
}

impl AirHazard {
    pub fn kind(&self) -> Kind {
        match self.hazard.as_str() {
            "TS" | "TSGR" | "CONVECTIVE" | "TC" | "CB" => Kind::Storm,
            "TURB" | "TURB-HI" | "TURB-LO" | "MTW" => Kind::Turbulence,
            "ICE" | "M_FZLVL" | "FZLVL" => Kind::Ice,
            "VA" => Kind::Ash,
            "IFR" | "MT_OBSC" => Kind::Cloud,
            "SFC_WND" | "SFC_WIND" | "LLWS" | "DS" | "SS" => Kind::Wind,
            _ => Kind::Other,
        }
    }

    /// "Severe turbulence", "Thunderstorms", "Volcanic ash".
    pub fn title(&self) -> String {
        let what = match self.hazard.as_str() {
            "TS" | "CONVECTIVE" | "CB" => "thunderstorms",
            "TSGR" => "thunderstorms with hail",
            "TC" => "tropical cyclone",
            "TURB" => "turbulence",
            "TURB-HI" => "turbulence at high altitude",
            "TURB-LO" => "turbulence at low altitude",
            "MTW" => "mountain waves",
            "ICE" => "icing",
            "M_FZLVL" => "several freezing levels",
            "VA" => "volcanic ash",
            "IFR" => "low clouds or poor visibility",
            "MT_OBSC" => "mountains hidden by cloud",
            "SFC_WND" | "SFC_WIND" => "strong wind at the ground",
            "LLWS" => "sudden wind changes near the ground",
            "DS" => "dust storm",
            "SS" => "sandstorm",
            "" => "flight hazard",
            other => other,
        };
        let lead = match self.qual.as_str() {
            "SEV" => "severe ",
            "MOD" => "moderate ",
            "HVY" => "heavy ",
            _ => "",
        };
        let t = format!("{lead}{what}");
        let mut c = t.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    }

    /// "surface to 7,000 ft", "up to 35,000 ft"; empty when no height is given.
    pub fn heights(&self) -> String {
        let ft = |n: f64| if n <= 0.0 { "surface".to_string() } else { format!("{} ft", crate::geo::commas(n)) };
        match (self.base_ft, self.top_ft) {
            (Some(a), Some(b)) => format!("{} to {}", ft(a), ft(b)),
            (None, Some(b)) => format!("up to {}", ft(b)),
            (Some(a), None) => format!("from {}", ft(a)),
            _ => String::new(),
        }
    }
}

/// One line of a CSV file: fields may stand in quotes, with a quote inside written twice.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                out.last_mut().expect("one field").push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            c => out.last_mut().expect("one field").push(c),
        }
    }
    out
}

/// Reads the Aviation Weather Center's file of all current reports. `time` reads its dates.
/// The newest report of each station is kept.
pub fn metars(csv: &str, time: impl Fn(&str) -> Option<f64>) -> Vec<Metar> {
    let mut lines = csv.lines().map(|l| l.trim_end_matches('\r')).skip_while(|l| !l.starts_with("raw_text,"));
    let Some(head) = lines.next().map(fields) else { return vec![] };
    let col = |name: &str| head.iter().position(|h| h == name).unwrap_or(usize::MAX);
    let [id, at, lat, lon] = ["station_id", "observation_time", "latitude", "longitude"].map(col);
    let [temp, dew, dir, kt, gust] = ["temp_c", "dewpoint_c", "wind_dir_degrees", "wind_speed_kt", "wind_gust_kt"].map(col);
    let [vis, alt, cat, vert] = ["visibility_statute_mi", "altim_in_hg", "flight_category", "vert_vis_ft"].map(col);
    let raw = col("raw_text");
    // Up to four cloud layers, each a cover and then its height, all under the same two names.
    let clouds: Vec<usize> = (0..head.len()).filter(|&i| head[i] == "sky_cover").collect();
    let mut best: std::collections::BTreeMap<String, Metar> = Default::default();
    for f in lines.map(fields) {
        let text = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        let num = |i: usize| text(i).parse::<f64>().ok().filter(|n| n.is_finite());
        let code = text(id);
        let (Some(la), Some(lo), Some(t)) = (num(lat), num(lon), time(text(at))) else { continue };
        let good = (3..=5).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        // A station with no known place is sent at 0, 0.
        if !good || !(-90.0..=90.0).contains(&la) || !(-180.0..=180.0).contains(&lo) || (la == 0.0 && lo == 0.0) {
            continue;
        }
        if best.get(code).is_some_and(|m| m.t >= t) {
            continue;
        }
        let low = clouds.iter().filter(|&&i| matches!(text(i), "BKN" | "OVC" | "OVX")).filter_map(|&i| num(i + 1)).reduce(f64::min);
        let m = Metar {
            id: code.into(),
            name: String::new(),
            lat: la,
            lon: lo,
            t,
            cat: Some(text(cat)).filter(|c| matches!(*c, "VFR" | "MVFR" | "IFR" | "LIFR")).unwrap_or("").into(),
            dir: num(dir),
            kt: num(kt),
            gust: num(gust),
            vis: text(vis).into(),
            temp_c: num(temp),
            dew_c: num(dew),
            in_hg: num(alt),
            ceiling_ft: low.or_else(|| num(vert)),
            raw: text(raw).chars().take(400).collect(),
        };
        best.insert(code.into(), m);
    }
    best.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Lines the Aviation Weather Center sent on December 26, 2026; the older KJFK line is that one an hour earlier.
    const HEAD: &str = "raw_text,station_id,observation_time,latitude,longitude,temp_c,dewpoint_c,wind_dir_degrees,wind_speed_kt,wind_gust_kt,visibility_statute_mi,altim_in_hg,sea_level_pressure_mb,corrected,auto,auto_station,maintenance_indicator_on,no_signal,lightning_sensor_off,freezing_rain_sensor_off,present_weather_sensor_off,wx_string,sky_cover,cloud_base_ft_agl,sky_cover,cloud_base_ft_agl,sky_cover,cloud_base_ft_agl,sky_cover,cloud_base_ft_agl,flight_category,three_hr_pressure_tendency_mb,maxT_c,minT_c,maxT24hr_c,minT24hr_c,precip_in,pcp3hr_in,pcp6hr_in,pcp24hr_in,snow_in,vert_vis_ft,metar_type,elevation_m";
    const ROWS: &str = r#""METAR KJFK 260751Z 26014KT 10SM CLR 02/M07 A3029 RMK AO2 SLP256 T00171067 $",KJFK,2026-12-26T07:51:00.000Z,40.6392,-73.7639,1.7,-6.7,260,14,,10+,30.29,1025.6,,,TRUE,TRUE,,,,,,,,,,,,,,VFR,,,,,,,,,,,,METAR,3
"METAR KJFK 260651Z 26012KT 10SM CLR 02/M07 A3029",KJFK,2026-12-26T06:51:00.000Z,40.6392,-73.7639,2,-7,260,12,,10+,30.29,,,,,,,,,,,,,,,,,,,VFR,,,,,,,,,,,,METAR,3
"SPECI CYPX 260843Z AUTO 06016G21KT 4SM -SN FEW009 SCT016 BKN024 OVC038 M04/M05 A2890 RMK SLP792",CYPX,2026-12-26T08:43:00.000Z,60.0450,-77.2810,-4,-5,60,16,21,4,28.90,979.2,,TRUE,,,,,,,-SN,FEW,900,SCT,1600,BKN,2400,OVC,3800,MVFR,,,,,,,,,,,,SPECI,10
"SPECI YFRT 260843Z AUTO 14020KT 9999 // NCD 37/08 Q1010",YFRT,2026-12-26T08:43:00.000Z,-30.8480,128.1140,37,8,140,20,,6+,29.82,,,TRUE,,,,,,,,,,,,,,,,null,,,,,,,,,,,,SPECI,159
"METAR XXXX 260843Z",XXXX,2026-12-26T08:43:00.000Z,0.0000,0.0000,,,,,,,,,,,,,,,,,,,,,,,,,,VFR,,,,,,,,,,,,METAR,
"#;

    fn day(s: &str) -> Option<f64> {
        // Enough of a clock for the lines above.
        let (h, m) = s.split_once('T')?.1.split_once(':')?;
        Some(h.parse::<f64>().ok()? * 60.0 + m.get(..2)?.parse::<f64>().ok()?)
    }

    #[test]
    fn reads_the_centers_own_lines() {
        let m = metars(&format!("No errors\n5 results\n{HEAD}\n{ROWS}"), day);
        assert_eq!(m.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["CYPX", "KJFK", "YFRT"], "one each, and none at 0, 0");
        let (c, j, y) = (&m[0], &m[1], &m[2]);
        assert_eq!((c.cat.as_str(), c.ceiling_ft, c.gust, c.vis.as_str()), ("MVFR", Some(2400.0), Some(21.0), "4"));
        assert_eq!((j.t, j.kt, j.dir, j.temp_c), (471.0, Some(14.0), Some(260.0), Some(1.7)), "the newer report");
        assert_eq!((j.ceiling_ft, j.vis.as_str(), j.in_hg), (None, "10+", Some(30.29)));
        assert!(j.raw.starts_with("METAR KJFK 260751Z"));
        assert_eq!(y.cat, "", "\"null\" is no category");
        assert!(metars("<html>busy</html>", day).is_empty());
        assert_eq!(fields(r#""a ""b"", c",,d"#), ["a \"b\", c", "", "d"]);
    }

    #[test]
    fn hazards_in_plain_words() {
        let h = |hazard: &str, qual: &str| AirHazard { hazard: hazard.into(), qual: qual.into(), ..Default::default() };
        assert_eq!(h("TURB", "SEV").title(), "Severe turbulence");
        assert_eq!(h("CONVECTIVE", "").title(), "Thunderstorms");
        assert_eq!(h("VA", "ERUPTION MT IBU").title(), "Volcanic ash");
        assert_eq!(h("RDOACT", "").title(), "RDOACT", "an unknown word is shown as sent");
        assert_eq!((h("MTW", "SEV").kind(), h("CONVECTIVE", "").kind(), h("LLWS", "").kind()), (Kind::Turbulence, Kind::Storm, Kind::Wind));
        let at = |a, b| AirHazard { base_ft: a, top_ft: b, ..Default::default() }.heights();
        assert_eq!(at(Some(0.0), Some(7000.0)), "surface to 7,000 ft");
        assert_eq!((at(None, Some(35000.0)), at(None, None)), ("up to 35,000 ft".into(), String::new()));
    }
}
