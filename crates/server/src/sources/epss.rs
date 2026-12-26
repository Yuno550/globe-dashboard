//! FIRST EPSS: the chance that a bug gets used in attacks in the next 30 days.
//! One call covers every CVE in the KEV list. Free for public use; FIRST asks
//! for credit, which the Cyber panel and CREDITS.md give.

use crate::http::Fetcher;
use crate::sources::{kev, Out};
use crate::state::Store;
use crate::util::{f, raw_json, s};
use serde_json::Value;

pub const URL: &str = "https://api.first.org/data/v1/epss";

/// The comma-joined CVE list stays under the API's 2000-character cap.
pub fn url(cves: &[String]) -> String {
    let mut list = String::new();
    for c in cves {
        if list.len() + c.len() + 1 > 1900 {
            break;
        }
        if !list.is_empty() {
            list.push(',');
        }
        list.push_str(c);
    }
    format!("{URL}?cve={list}")
}

/// cve -> "score|percentile", both 0..1.
pub fn parse(raw: &Value, out: &mut Out) {
    for row in raw.get("data").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        let cve = s(row, "cve");
        let (Some(score), Some(pct)) = (f(row, "epss"), f(row, "percentile")) else { continue };
        if cve.starts_with("CVE-") && (0.0..=1.0).contains(&score) {
            out.tags.insert(cve.clone(), format!("{score}|{pct}"));
            out.raw.insert(format!("epss-{cve}"), raw_json(row));
        }
    }
}

/// "EPSS 94% (top 1%)" for a tag value.
pub fn words(tag: &str) -> Option<String> {
    let (a, b) = tag.split_once('|')?;
    let (score, pct): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    let top = ((1.0 - pct) * 100.0).max(0.1);
    Some(format!("EPSS {:.0}% chance of attacks in 30 days (top {:.0}%)", score * 100.0, top.ceil()))
}

pub async fn fetch(fx: &Fetcher, store: &Store) -> Result<Out, String> {
    let cves = kev::wanted(store)?;
    if cves.is_empty() {
        return Ok(Out { note: "No new exploited bugs to score".into(), ..Default::default() });
    }
    let raw = fx.json(&url(&cves)).await?;
    if !raw.get("data").is_some_and(Value::is_array) {
        return Err("EPSS answer had no \"data\" list".into());
    }
    let mut out = Out::default();
    parse(&raw, &mut out);
    out.note = format!("Scores for {} of {} bugs", out.tags.len(), cves.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn waits_for_the_kev_list_instead_of_resting_half_a_day() {
        let (fx, store) = (Fetcher::new(""), Store::default());
        assert!(fetch(&fx, &store).await.unwrap_err().contains("KEV"));
        store.set_err(crate::sources::Id::Kev, "down".into(), 1, "closed", 0.0);
        assert!(fetch(&fx, &store).await.is_err(), "still nothing to look up");
        store.set_ok(crate::sources::Id::Kev, Out::default(), 1.0, 1.0, 2.0);
        assert!(fetch(&fx, &store).await.unwrap().tags.is_empty(), "loaded, and no new bugs");
    }

    #[test]
    fn parses_scores() {
        let raw = serde_json::json!({"status": "OK", "data": [
            {"cve": "CVE-2021-44228", "epss": "0.944160000", "percentile": "0.999900000", "date": "2026-12-15"},
            {"cve": "junk", "epss": "0.5", "percentile": "0.5"}
        ]});
        let mut out = Out::default();
        parse(&raw, &mut out);
        assert_eq!(out.tags.len(), 1);
        let w = words(&out.tags["CVE-2021-44228"]).unwrap();
        assert_eq!(w, "EPSS 94% chance of attacks in 30 days (top 1%)");
        assert!(url(&["CVE-1".into(), "CVE-2".into()]).ends_with("?cve=CVE-1,CVE-2"));
        let many: Vec<String> = (0..500).map(|i| format!("CVE-2026-{i:05}")).collect();
        assert!(url(&many).len() < 2000);
    }
}
