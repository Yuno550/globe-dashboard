//! Hong Kong's buildings from the Lands Department's "Building" dataset on the
//! Common Spatial Data Infrastructure (CSDI) Portal, read through the portal's
//! public WFS as GeoJSON, with no key.
//!
//! Each building is a footprint with a base height and a top height (metres
//! above the Hong Kong Principal Datum), so this app raises each footprint
//! from its base to its top: a plain block (like an LoD1 model), not the real
//! roof shape. The data is free for commercial and non-commercial use under
//! the CSDI Portal's terms, which ask that the Government and the CSDI Portal
//! are named as the source and that the Government's ownership is acknowledged.

use crate::citymodels::Building;
use serde_json::Value;

/// The dataset's WFS (CSDI dataset landsd_rcd_1637211194312_35158, layer csdi:Building).
pub const WFS: &str = "https://portal.csdi.gov.hk/server/services/common/landsd_rcd_1637211194312_35158/MapServer/WFSServer";
/// Buildings asked for per page (the service's own cap is 10,000).
pub const PAGE: usize = 2000;
/// How far past a square the box reaches, in degrees (about 100 m).
pub const MARGIN: f64 = 0.001;
/// The tallest building in Hong Kong is under 500 m; anything far above is a data slip.
const MAX_TOP_M: f64 = 700.0;

/// One page of buildings in a box (degrees), as GeoJSON in longitude, latitude.
/// WFS 2.0 boxes in EPSG:4326 are written latitude first.
pub fn url(s: f64, w: f64, n: f64, e: f64, start: usize) -> String {
    format!(
        "{WFS}?service=WFS&version=2.0.0&request=GetFeature&typeNames=csdi:Building&outputFormat=GeoJSON&srsName=EPSG:4326\
         &bbox={s:.6},{w:.6},{n:.6},{e:.6},urn:ogc:def:crs:EPSG::4326&count={PAGE}&startIndex={start}"
    )
}

/// Twice the signed area of a ring in longitude, latitude (positive when anticlockwise).
fn area2(r: &[[f64; 2]]) -> f64 {
    r.iter().zip(r.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum()
}

/// A GeoJSON ring ([[lon, lat], …]) without its closing point; None when it has
/// fewer than three points or a bad number.
fn ring(v: &Value) -> Option<Vec<[f64; 2]>> {
    let mut pts: Vec<[f64; 2]> = v
        .as_array()?
        .iter()
        .map(|p| {
            let p = p.as_array()?;
            let (lon, lat) = (p.first()?.as_f64()?, p.get(1)?.as_f64()?);
            ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some([lon, lat])
        })
        .collect::<Option<_>>()?;
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    (pts.len() >= 3).then_some(pts)
}

/// A footprint (outer ring, then holes, in longitude and latitude) raised from
/// `base` to `top` metres: one roof face and one wall per edge. The outer ring
/// is turned anticlockwise and holes clockwise, so every face points outward.
pub fn extrude(polygons: &[Vec<Vec<[f64; 2]>>], base: f64, top: f64) -> Building {
    let mut polys = Vec::new();
    for rings in polygons {
        let mut roof = Vec::new();
        for (k, r) in rings.iter().enumerate() {
            let mut r = r.clone();
            let ccw = area2(&r) > 0.0;
            if (k == 0) != ccw {
                r.reverse();
            }
            for (&a, &b) in r.iter().zip(r.iter().cycle().skip(1)) {
                if a == b {
                    continue;
                }
                polys.push(vec![vec![[a[1], a[0], base], [b[1], b[0], base], [b[1], b[0], top], [a[1], a[0], top]]]);
            }
            roof.push(r.iter().map(|p| [p[1], p[0], top]).collect());
        }
        polys.push(roof);
    }
    Building { polys }
}

/// One footprint as the WFS sent it: its outer rings and holes in longitude,
/// latitude, and its base and top heights (metres above Principal Datum).
pub struct Footprint {
    pub id: String,
    pub base: f64,
    pub top: f64,
    pub shapes: Vec<Vec<Vec<[f64; 2]>>>,
}

/// One page of the WFS answer: the buildings that have both heights, and how
/// many features the page held (to know when the last page has come).
pub fn parse(v: &Value) -> (Vec<Footprint>, usize) {
    let feats = v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for f in feats {
        let Some(p) = f.get("properties") else { continue };
        let status = p.get("Status").and_then(Value::as_str).unwrap_or("");
        if !status.is_empty() && !status.eq_ignore_ascii_case("Active") {
            continue;
        }
        // Only the heights the Lands Department measured; a building without them is left to the map.
        let (Some(base), Some(top)) = (p.get("BaseHeight").and_then(Value::as_f64), p.get("TopHeight").and_then(Value::as_f64)) else {
            continue;
        };
        if !(base.is_finite() && top.is_finite()) || top - base < 1.0 || top > MAX_TOP_M || base < -50.0 {
            continue;
        }
        let Some(g) = f.get("geometry") else { continue };
        let coords = g.get("coordinates");
        let polys: Vec<&Value> = match g.get("type").and_then(Value::as_str) {
            Some("Polygon") => coords.into_iter().collect(),
            Some("MultiPolygon") => coords.and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default(),
            _ => continue,
        };
        let shapes: Vec<Vec<Vec<[f64; 2]>>> = polys
            .iter()
            .filter_map(|pg| {
                let all = pg.as_array()?;
                // The outer ring must be good; a bad hole is just left out.
                let mut rings = vec![ring(all.first()?)?];
                rings.extend(all.iter().skip(1).filter_map(ring));
                Some(rings)
            })
            .collect();
        if shapes.is_empty() {
            continue;
        }
        let id = match p.get("OBJECTID").and_then(Value::as_i64) {
            Some(n) => n.to_string(),
            None => f.get("id").and_then(Value::as_str).unwrap_or("").chars().take(40).collect(),
        };
        if id.is_empty() {
            continue;
        }
        out.push(Footprint { id, base, top, shapes });
    }
    (out, feats.len())
}

/// True when the point lies inside the ring (even-odd rule).
fn inside(pt: [f64; 2], r: &[[f64; 2]]) -> bool {
    let mut c = false;
    for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
        if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < a[0] + (pt[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            c = !c;
        }
    }
    c
}

/// Side of one cell of `Cells`, in degrees (about 55 m).
const CELL: f64 = 0.0005;
/// An outline wider than this many cells a side goes in every cell's list instead.
const WIDE: i64 = 40;

/// The footprints whose outer outline's box touches each cell of a CELL-degree grid.
struct Cells {
    map: std::collections::HashMap<(i64, i64), Vec<usize>>,
    wide: Vec<usize>,
    /// What `at` gives for a cell no outline reaches.
    none: Vec<usize>,
}

impl Cells {
    fn new(fps: &[Footprint]) -> Self {
        let mut map: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        let mut wide = Vec::new();
        for (j, f) in fps.iter().enumerate() {
            let pts = f.shapes.iter().filter_map(|s| s.first()).flatten();
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for p in pts {
                (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
            }
            if x0 > x1 {
                continue;
            }
            let (cx0, cy0, cx1, cy1) = (cell(x0), cell(y0), cell(x1), cell(y1));
            if cx1 - cx0 > WIDE || cy1 - cy0 > WIDE {
                wide.push(j);
                continue;
            }
            for cx in cx0..=cx1 {
                for cy in cy0..=cy1 {
                    map.entry((cx, cy)).or_default().push(j);
                }
            }
        }
        Cells { map, wide, none: Vec::new() }
    }

    /// The footprints that may hold the point (lon, lat).
    fn at(&self, pt: [f64; 2]) -> impl Iterator<Item = &usize> {
        let here = self.map.get(&(cell(pt[0]), cell(pt[1]))).unwrap_or(&self.none);
        here.iter().chain(self.wide.iter())
    }
}

fn cell(d: f64) -> i64 {
    (d / CELL).floor() as i64
}

/// A square's footprints as blocks. A tower's base height is the roof of the
/// podium it stands on (One IFC starts at 33.9 m, its podium's top), but the
/// page stands every block on the ground, so a block standing on another one
/// (its middle inside that one's outline, which reaches up to its base) is
/// carried down to that one's base. Without this every tower on a podium would
/// come out short by the podium's height.
pub fn blocks(fps: Vec<Footprint>) -> Vec<(String, Building)> {
    let mid: Vec<[f64; 2]> = fps
        .iter()
        .map(|f| {
            let r = &f.shapes[0][0];
            let n = r.len() as f64;
            [r.iter().map(|p| p[0]).sum::<f64>() / n, r.iter().map(|p| p[1]).sum::<f64>() / n]
        })
        .collect();
    let mut low: Vec<f64> = fps.iter().map(|f| f.base).collect();
    // Which footprints' outlines reach each small cell, so a block is only checked
    // against the few near its middle, not every footprint in the square (a busy
    // square holds thousands: every pair would be millions of checks a round).
    let near = Cells::new(&fps);
    // A few rounds, for a tower on a podium on a podium.
    for _ in 0..4 {
        let mut changed = false;
        for (i, b) in fps.iter().enumerate() {
            for &j in near.at(mid[i]) {
                let p = &fps[j];
                if i == j || p.top < b.base - 1.0 || p.base > b.base - 0.5 || low[j] >= low[i] {
                    continue;
                }
                if p.shapes.iter().any(|s| inside(mid[i], &s[0])) {
                    low[i] = low[j];
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    fps.into_iter().zip(low).map(|(f, base)| (f.id, extrude(&f.shapes, base, f.top))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opencity::{centred_in, providers_for, square_code, Provider};

    /// One IFC's outline (longitude, latitude), as the CSDI WFS sent it on 2026-12-17.
    const IFC1: &[[f64; 2]] = &[
        [114.15708121, 22.28533872],
        [114.15707278, 22.28534884],
        [114.15705358, 22.28533498],
        [114.15702697, 22.28536690],
        [114.15700211, 22.28534877],
        [114.15699813, 22.28535061],
        [114.15699542, 22.28535155],
        [114.15699253, 22.28535195],
        [114.15698965, 22.28535234],
        [114.15698677, 22.28535273],
        [114.15698388, 22.28535308],
        [114.15698099, 22.28535340],
        [114.15697810, 22.28535369],
        [114.15697520, 22.28535396],
        [114.15697230, 22.28535419],
        [114.15696940, 22.28535439],
        [114.15696649, 22.28535455],
        [114.15696360, 22.28535480],
        [114.15694531, 22.28537652],
        [114.15691111, 22.28535189],
        [114.15689662, 22.28536935],
        [114.15669952, 22.28522667],
        [114.15671375, 22.28520964],
        [114.15667990, 22.28518521],
        [114.15669754, 22.28516328],
        [114.15669720, 22.28516040],
        [114.15669672, 22.28515773],
        [114.15669618, 22.28515507],
        [114.15669569, 22.28515240],
        [114.15669524, 22.28514972],
        [114.15669483, 22.28514704],
        [114.15669444, 22.28514435],
        [114.15669409, 22.28514166],
        [114.15669377, 22.28513897],
        [114.15669348, 22.28513628],
        [114.15669322, 22.28513358],
        [114.15669300, 22.28513088],
        [114.15669278, 22.28512817],
        [114.15669298, 22.28512550],
        [114.15666957, 22.28510920],
        [114.15669632, 22.28507709],
        [114.15667713, 22.28506323],
        [114.15683034, 22.28487942],
        [114.15684954, 22.28489328],
        [114.15687615, 22.28486137],
        [114.15689886, 22.28487734],
        [114.15690304, 22.28487680],
        [114.15690590, 22.28487630],
        [114.15690877, 22.28487583],
        [114.15691164, 22.28487540],
        [114.15691452, 22.28487500],
        [114.15691740, 22.28487462],
        [114.15692029, 22.28487428],
        [114.15692318, 22.28487397],
        [114.15692608, 22.28487369],
        [114.15692898, 22.28487344],
        [114.15693188, 22.28487322],
        [114.15693478, 22.28487302],
        [114.15693769, 22.28487286],
        [114.15694060, 22.28487294],
        [114.15695781, 22.28485174],
        [114.15699364, 22.28487756],
        [114.15700849, 22.28485969],
        [114.15720266, 22.28500272],
        [114.15718842, 22.28501975],
        [114.15722228, 22.28504418],
        [114.15720376, 22.28506712],
        [114.15720471, 22.28507196],
        [114.15720520, 22.28507463],
        [114.15720566, 22.28507730],
        [114.15720608, 22.28507998],
        [114.15720647, 22.28508267],
        [114.15720683, 22.28508536],
        [114.15720716, 22.28508805],
        [114.15720746, 22.28509074],
        [114.15720772, 22.28509344],
        [114.15720795, 22.28509614],
        [114.15720814, 22.28509884],
        [114.15720841, 22.28510328],
        [114.15723260, 22.28512019],
        [114.15720585, 22.28515230],
        [114.15722505, 22.28516616],
        [114.15711037, 22.28530374],
        [114.15708121, 22.28533872],
    ];

    /// The outline of the podium under One IFC, as the CSDI WFS sent it on 2026-12-17.
    const PODIUM: &[[f64; 2]] = &[
        [114.15689662, 22.28536935],
        [114.15685023, 22.28533577],
        [114.15684622, 22.28533416],
        [114.15684211, 22.28533241],
        [114.15683802, 22.28533060],
        [114.15683397, 22.28532872],
        [114.15682995, 22.28532678],
        [114.15682597, 22.28532477],
        [114.15682203, 22.28532269],
        [114.15681813, 22.28532056],
        [114.15681428, 22.28531836],
        [114.15681046, 22.28531610],
        [114.15680668, 22.28531378],
        [114.15680459, 22.28531243],
        [114.15680296, 22.28531139],
        [114.15679927, 22.28530895],
        [114.15679743, 22.28530768],
        [114.15679563, 22.28530644],
        [114.15679204, 22.28530388],
        [114.15678849, 22.28530126],
        [114.15678500, 22.28529859],
        [114.15678156, 22.28529585],
        [114.15677817, 22.28529306],
        [114.15677483, 22.28529021],
        [114.15677155, 22.28528731],
        [114.15676832, 22.28528436],
        [114.15676515, 22.28528136],
        [114.15676203, 22.28527831],
        [114.15675898, 22.28527520],
        [114.15675597, 22.28527205],
        [114.15675303, 22.28526884],
        [114.15675016, 22.28526560],
        [114.15674733, 22.28526230],
        [114.15674524, 22.28525977],
        [114.15669952, 22.28522666],
        [114.15671376, 22.28520963],
        [114.15667990, 22.28518521],
        [114.15669754, 22.28516329],
        [114.15669297, 22.28512550],
        [114.15666957, 22.28510920],
        [114.15669633, 22.28507709],
        [114.15667713, 22.28506323],
        [114.15671222, 22.28502113],
        [114.15671297, 22.28501946],
        [114.15671477, 22.28501559],
        [114.15671665, 22.28501176],
        [114.15671860, 22.28500796],
        [114.15672062, 22.28500420],
        [114.15672270, 22.28500046],
        [114.15672487, 22.28499676],
        [114.15672710, 22.28499309],
        [114.15672939, 22.28498946],
        [114.15673176, 22.28498588],
        [114.15673420, 22.28498232],
        [114.15673669, 22.28497881],
        [114.15673925, 22.28497534],
        [114.15674188, 22.28497192],
        [114.15674458, 22.28496853],
        [114.15674734, 22.28496519],
        [114.15675015, 22.28496189],
        [114.15675303, 22.28495864],
        [114.15675597, 22.28495544],
        [114.15675897, 22.28495228],
        [114.15676203, 22.28494918],
        [114.15676515, 22.28494613],
        [114.15676832, 22.28494312],
        [114.15677154, 22.28494018],
        [114.15677483, 22.28493728],
        [114.15677817, 22.28493443],
        [114.15678156, 22.28493164],
        [114.15678500, 22.28492891],
        [114.15678850, 22.28492623],
        [114.15679204, 22.28492361],
        [114.15679383, 22.28492233],
        [114.15683034, 22.28487943],
        [114.15684954, 22.28489328],
        [114.15685349, 22.28488854],
        [114.15683346, 22.28487341],
        [114.15682663, 22.28486825],
        [114.15682200, 22.28486475],
        [114.15690766, 22.28476287],
        [114.15707773, 22.28488504],
        [114.15706737, 22.28489796],
        [114.15706940, 22.28489890],
        [114.15707341, 22.28490085],
        [114.15707738, 22.28490286],
        [114.15708132, 22.28490493],
        [114.15708521, 22.28490707],
        [114.15708908, 22.28490928],
        [114.15709289, 22.28491154],
        [114.15709666, 22.28491387],
        [114.15710039, 22.28491626],
        [114.15710407, 22.28491871],
        [114.15710770, 22.28492122],
        [114.15711129, 22.28492378],
        [114.15711484, 22.28492641],
        [114.15711832, 22.28492909],
        [114.15712176, 22.28493183],
        [114.15712515, 22.28493462],
        [114.15712848, 22.28493747],
        [114.15713176, 22.28494037],
        [114.15713499, 22.28494333],
        [114.15713815, 22.28494633],
        [114.15714127, 22.28494939],
        [114.15714432, 22.28495250],
        [114.15714732, 22.28495566],
        [114.15715025, 22.28495886],
        [114.15715313, 22.28496211],
        [114.15715594, 22.28496541],
        [114.15715869, 22.28496876],
        [114.15716138, 22.28497215],
        [114.15716153, 22.28497235],
        [114.15718432, 22.28498922],
        [114.15724649, 22.28495251],
        [114.15731941, 22.28506294],
        [114.15741793, 22.28500517],
        [114.15746873, 22.28508211],
        [114.15717544, 22.28525411],
        [114.15716928, 22.28524460],
        [114.15716872, 22.28524541],
        [114.15716622, 22.28524892],
        [114.15716365, 22.28525239],
        [114.15716102, 22.28525581],
        [114.15715832, 22.28525919],
        [114.15715556, 22.28526253],
        [114.15715330, 22.28526516],
        [114.15714084, 22.28527852],
        [114.15712967, 22.28528897],
        [114.15711609, 22.28530011],
        [114.15711037, 22.28530375],
        [114.15707278, 22.28534884],
        [114.15705358, 22.28533498],
        [114.15702697, 22.28536690],
        [114.15700211, 22.28534877],
        [114.15699677, 22.28535108],
        [114.15699398, 22.28535175],
        [114.15698388, 22.28535308],
        [114.15697520, 22.28535396],
        [114.15696359, 22.28535481],
        [114.15694531, 22.28537652],
        [114.15691111, 22.28535189],
        [114.15689662, 22.28536935],
    ];

    /// One International Finance Centre's tower and the podium under it, as the
    /// CSDI WFS sent them on 2026-12-17 (box 22.284,114.157,22.286,114.16,
    /// rings in full), and Three Exchange Square's open-sided structure, which
    /// has no heights (its ring left out here).
    fn sample() -> Value {
        let ifc1 = serde_json::to_value(IFC1).unwrap();
        let podium = serde_json::to_value(PODIUM).unwrap();
        serde_json::json!({
            "type": "FeatureCollection",
            "crs": {"type": "name", "properties": {"name": "EPSG:4326"}},
            "features": [
                {"type": "Feature", "geometry": {"type": "MultiPolygon", "coordinates": [[ifc1]]},
                 "properties": {"OBJECTID": 160929, "BuildingBlockType": "Tower", "Status": "Active",
                    "BuildingNameEN": "One International Finance Centre", "BaseHeight": 33.9, "TopHeight": 203.7, "Storeys": 35}},
                {"type": "Feature", "geometry": {"type": "MultiPolygon", "coordinates": [[podium]]},
                 "properties": {"OBJECTID": 231934, "BuildingBlockType": "Podium", "Status": "Active",
                    "BuildingNameEN": null, "BaseHeight": 3.5, "TopHeight": 33.9, "Storeys": 7, "StoreysInBasement": 4}},
                {"type": "Feature",
                 "properties": {"OBJECTID": 98721, "BuildingBlockType": "Open-sided Structure", "Status": "Active",
                    "BuildingNameEN": "THREE EXCHANGE SQUARE", "BaseHeight": null, "TopHeight": null, "Storeys": null}}
            ]
        })
    }

    fn heights(b: &Building) -> (f64, f64) {
        let hs = b.polys.iter().flatten().flatten().map(|p| p[2]);
        (hs.clone().fold(f64::INFINITY, f64::min), hs.fold(f64::NEG_INFINITY, f64::max))
    }

    #[test]
    fn footprints_become_blocks_with_their_heights() {
        let (fps, n) = parse(&sample());
        assert_eq!(n, 3);
        assert_eq!(fps.len(), 2, "a building without heights is left to the map");
        assert_eq!(fps[0].id, "160929");
        assert_eq!((fps[0].base, fps[0].top), (33.9, 203.7));
        assert_eq!(fps[0].shapes[0][0].len(), 83, "the closing point is dropped");
        let b = blocks(fps);
        let (_, tower) = &b[0];
        // 83 walls and a roof.
        assert_eq!(tower.polys.len(), 84);
        let roof = &tower.polys[83][0];
        assert!(roof.iter().all(|p| (p[2] - 203.7).abs() < 1e-9));
        assert!((roof[0][0] - 22.285).abs() < 0.001 && (roof[0][1] - 114.157).abs() < 0.001, "latitude first: {:?}", roof[0]);
        assert!(area2(&roof.iter().map(|p| [p[1], p[0]]).collect::<Vec<_>>()) > 0.0, "the roof faces up");
        let (s, w, dh, dw) = crate::opencity::square_box(&square_code(22.2851, 114.1569).unwrap()).unwrap();
        assert!(centred_in(tower, s, w, dh, dw));
    }

    #[test]
    fn the_cell_index_finds_the_podium_under_a_tower_and_nothing_far_off() {
        let fps = parse(&sample()).0;
        let cells = Cells::new(&fps);
        let r = &fps[0].shapes[0][0];
        let n = r.len() as f64;
        let mid = [r.iter().map(|p| p[0]).sum::<f64>() / n, r.iter().map(|p| p[1]).sum::<f64>() / n];
        let here: Vec<usize> = cells.at(mid).copied().collect();
        assert!(here.contains(&0) && here.contains(&1), "the tower and its podium: {here:?}");
        // A kilometre east there is nothing to check.
        assert_eq!(cells.at([mid[0] + 0.01, mid[1]]).count(), 0);
    }

    #[test]
    fn a_tower_on_a_podium_reaches_down_to_the_podium_base() {
        // The page stands each block's lowest point on the ground, so One IFC
        // (base 33.9 m, the podium's roof) must start where its podium starts.
        let b = blocks(parse(&sample()).0);
        assert_eq!(heights(&b[0].1), (3.5, 203.7));
        assert_eq!(heights(&b[1].1), (3.5, 33.9));
        // Alone, with no podium in the answer, the tower keeps its own base.
        let mut fps = parse(&sample()).0;
        fps.truncate(1);
        assert_eq!(heights(&blocks(fps)[0].1), (33.9, 203.7));
    }

    #[test]
    fn walls_face_out_and_holes_turn_the_other_way() {
        // A clockwise square with a clockwise hole: the outer ring is turned, the hole kept.
        let outer = vec![[0.0, 0.0], [0.0, 1e-4], [1e-4, 1e-4], [1e-4, 0.0]];
        let hole = vec![[3e-5, 3e-5], [3e-5, 6e-5], [6e-5, 6e-5], [6e-5, 3e-5]];
        let b = extrude(&[vec![outer, hole]], 0.0, 10.0);
        assert_eq!(b.polys.len(), 9);
        let roof = &b.polys[8];
        let r0: Vec<[f64; 2]> = roof[0].iter().map(|p| [p[1], p[0]]).collect();
        let r1: Vec<[f64; 2]> = roof[1].iter().map(|p| [p[1], p[0]]).collect();
        assert!(area2(&r0) > 0.0 && area2(&r1) < 0.0);
        // The first wall runs along an anticlockwise edge, so its outward side is to the right.
        let w = &b.polys[0][0];
        assert_eq!(w.len(), 4);
        assert!(w[0][2] == 0.0 && w[2][2] == 10.0);
    }

    #[test]
    fn hong_kong_squares_ask_the_lands_department() {
        for (la, lo) in [(22.2814, 114.1592), (22.3193, 114.1694), (22.3964, 113.9729), (22.4445, 114.0222)] {
            let c = square_code(la, lo).expect("a Hong Kong square");
            assert_eq!(providers_for(&c), vec![Provider::Hk], "{la},{lo}");
        }
        assert!(square_code(22.1987, 113.5439).is_none(), "Macau is outside");
        let u = url(22.28, 114.15, 22.29, 114.16, 0);
        assert!(u.starts_with(WFS) && u.contains("bbox=22.280000,114.150000,22.290000,114.160000,urn:ogc:def:crs:EPSG::4326"), "{u}");
        assert!(u.starts_with("https://"));
    }
}
