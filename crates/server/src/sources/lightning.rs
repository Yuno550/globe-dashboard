//! Lightning from NOAA's GOES Geostationary Lightning Mapper (GLM): the newest
//! Level 2 flash files from GOES-East and GOES-West, read straight from NOAA's
//! open data bucket on AWS. US government data, public domain, no key.
//! Only the newest minute from each satellite is read on each update, and a
//! file already read is never fetched again.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::now_ms;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// (bucket, label). GOES-19 is GOES-East and GOES-18 is GOES-West.
pub const SATS: &[(&str, &str)] = &[("noaa-goes19", "GOES-East"), ("noaa-goes18", "GOES-West")];
pub const URL: &str = "https://noaa-goes19.s3.amazonaws.com/";
/// Files per satellite per update: each file is 20 seconds.
const FILES: usize = 3;
/// Flashes stay on the map this long.
const KEEP_MS: f64 = 15.0 * 60_000.0;
const MAX_FILE: usize = 6 * 1024 * 1024;

/// File name -> its flashes [t, lat, lon].
static SEEN: Mutex<BTreeMap<String, (f64, Vec<[f64; 3]>)>> = Mutex::new(BTreeMap::new());

pub fn list_url(bucket: &str, now: f64) -> String {
    let d = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now as i64).unwrap_or_default();
    format!("https://{bucket}.s3.amazonaws.com/?list-type=2&prefix=GLM-L2-LCFA/{}/", d.format("%Y/%j/%H"))
}

/// The file names in an S3 listing, in order.
pub fn keys(xml: &str) -> Vec<String> {
    xml.split("<Key>").skip(1).filter_map(|p| p.split("</Key>").next()).filter(|k| k.ends_with(".nc")).map(str::to_string).collect()
}

/// Start time from a GLM file name: ..._sYYYYJJJHHMMSSs_...
pub fn file_time(key: &str) -> Option<f64> {
    let i = key.find("_s")? + 2;
    let st = key.get(i..i + 13)?;
    let dt = chrono::NaiveDateTime::parse_from_str(st, "%Y%j%H%M%S").ok()?;
    Some(dt.and_utc().timestamp_millis() as f64)
}

/// Flash positions from one GLM file.
pub fn flashes(bytes: &[u8], t: f64) -> Result<Vec<[f64; 3]>, String> {
    let file = netcdf_reader::NcFile::from_bytes_with_options(bytes, netcdf_reader::NcOpenOptions::default())
        .map_err(|e| format!("GLM file didn't open: {e}"))?;
    let lat: Vec<f64> = file.read_variable_as_f64("flash_lat").map_err(|e| format!("no flash_lat: {e}"))?.into_iter().collect();
    let lon: Vec<f64> = file.read_variable_as_f64("flash_lon").map_err(|e| format!("no flash_lon: {e}"))?.into_iter().collect();
    Ok(lat
        .iter()
        .zip(lon.iter())
        .filter(|(a, b)| a.abs() <= 90.0 && b.abs() <= 180.0)
        .map(|(a, b)| [t, (a * 100.0).round() / 100.0, (b * 100.0).round() / 100.0])
        .collect())
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let mut errs = Vec::new();
    let mut read = 0;
    for (bucket, label) in SATS {
        // This hour's files, and last hour's too in the first minutes of an hour.
        let mut names = Vec::new();
        for back in [3_600_000.0, 0.0] {
            if let Ok(xml) = fx.text(&list_url(bucket, now - back), "application/xml").await {
                names.extend(keys(&xml));
            }
        }
        if names.is_empty() {
            errs.push(format!("{label}: no file list"));
            continue;
        }
        names.sort();
        for key in names.iter().rev().take(FILES) {
            if SEEN.lock().map(|m| m.contains_key(key)).unwrap_or(false) {
                continue;
            }
            let t = file_time(key).unwrap_or(now);
            let url = format!("https://{bucket}.s3.amazonaws.com/{key}");
            match fx.bytes(&url, "application/octet-stream", MAX_FILE).await {
                Ok(b) => match flashes(&b, t) {
                    Ok(fl) => {
                        read += 1;
                        if let Ok(mut m) = SEEN.lock() {
                            m.insert(key.clone(), (t, fl));
                        }
                    }
                    Err(e) => errs.push(format!("{label}: {e}")),
                },
                Err(e) => errs.push(format!("{label}: {e}")),
            }
        }
    }
    let strikes: Vec<[f64; 3]> = {
        let mut m = SEEN.lock().map_err(|_| "lightning store is broken".to_string())?;
        m.retain(|_, (t, _)| now - *t < KEEP_MS);
        m.values().flat_map(|(_, v)| v.iter().copied()).collect()
    };
    if read == 0 && strikes.is_empty() && !errs.is_empty() {
        return Err(errs.join("; "));
    }
    let note = format!(
        "{} flashes in the last 15 minutes{}",
        strikes.len(),
        if errs.is_empty() { String::new() } else { format!(" ({})", errs.join("; ")) }
    );
    Ok(Out { strikes, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_times() {
        let xml = "<ListBucketResult><Contents><Key>GLM-L2-LCFA/2026/349/20/OR_GLM-L2-LCFA_G19_s20263492000000_e20263492000200_c20263492000220.nc</Key></Contents><Contents><Key>x.txt</Key></Contents></ListBucketResult>";
        let k = keys(xml);
        assert_eq!(k.len(), 1);
        let t = file_time(&k[0]).unwrap();
        assert_eq!(t, crate::util::parse_time("2026-12-15T20:00:00Z").unwrap());
        assert!(list_url("noaa-goes19", t).ends_with("prefix=GLM-L2-LCFA/2026/349/20/"));
        assert!(flashes(b"not a netcdf file", t).is_err());
    }
}
