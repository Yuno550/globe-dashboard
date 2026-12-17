//! NIST NVD: how severe each exploited bug is (CVSS). One CVE per call, at
//! most 4 calls per run spaced 7 seconds apart (NVD allows 5 per 30 seconds
//! without a key), and every answer is kept, so each CVE is asked for once.
//! This product uses the NVD API but is not endorsed or certified by the NVD.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::{kev, Id, Out};
use crate::state::Store;
use crate::util::{f, raw_json, s};
use serde_json::Value;
use std::time::Duration;

pub const URL: &str = "https://services.nvd.nist.gov/rest/json/cves/2.0";
pub const PER_RUN: usize = 4;
pub const NOTICE: &str = "This product uses the NVD API but is not endorsed or certified by the NVD.";

pub fn url(cve: &str) -> String {
    format!("{URL}?cveId={cve}")
}

/// What a CVE gets when NVD has no score for it yet (or no record at all).
pub const NO_SCORE: &str = "no score yet";

/// "9.8 CRITICAL" from the newest CVSS version NVD has for the CVE.
/// NVD answers a CVE it hasn't published yet with an empty list; that is
/// "no score yet", not a failure, so the run moves on to the other bugs.
pub fn severity(raw: &Value) -> Option<String> {
    let Some(first) = raw.get("vulnerabilities")?.as_array()?.first() else { return Some(NO_SCORE.into()) };
    let cve = first.get("cve")?;
    let Some(m) = cve.get("metrics") else { return Some(NO_SCORE.into()) };
    for key in ["cvssMetricV40", "cvssMetricV31", "cvssMetricV30", "cvssMetricV2"] {
        let Some(first) = m.get(key).and_then(Value::as_array).and_then(|a| a.first()) else { continue };
        let data = first.get("cvssData")?;
        let score = f(data, "baseScore")?;
        let sev = {
            let a = s(data, "baseSeverity");
            if a.is_empty() {
                s(first, "baseSeverity")
            } else {
                a
            }
        };
        return Some(format!("{score:.1} {}", sev.to_uppercase()).trim().to_string());
    }
    Some(NO_SCORE.into())
}

/// Which CVEs to ask about this run: never-asked ones first, then ones NVD
/// had no score for last time (it scores new bugs within days).
pub fn todo<'a>(cves: &'a [String], known: &std::collections::BTreeMap<String, String>) -> Vec<&'a String> {
    let mut v: Vec<&String> = cves.iter().filter(|c| !known.contains_key(*c)).collect();
    v.extend(cves.iter().filter(|c| known.get(*c).is_some_and(|t| t == NO_SCORE)));
    v.truncate(PER_RUN);
    v
}

pub async fn fetch(fx: &Fetcher, c: &Config, store: &Store) -> Result<Out, String> {
    let cves = store.with(Id::Kev, |s| kev::cves(&s.out.side)).unwrap_or_default();
    // Keep what we already know; ask only about new CVEs.
    let mut out = store.get(Id::Nvd).map(|s| s.out).unwrap_or_default();
    out.tags.retain(|k, _| cves.contains(k));
    out.raw.retain(|k, _| k.strip_prefix("nvd-").is_some_and(|c| cves.iter().any(|x| x == c)));
    let todo = todo(&cves, &out.tags);
    let mut errs = Vec::new();
    for (i, cve) in todo.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_secs(7)).await;
        }
        let res = if c.nvd_key.is_empty() { fx.json(&url(cve)).await } else { fx.json_with_header(&url(cve), "apiKey", &c.nvd_key).await };
        match res {
            Ok(v) => match severity(&v) {
                Some(sev) => {
                    out.tags.insert(cve.to_string(), sev);
                    out.raw.insert(format!("nvd-{cve}"), raw_json(&v));
                }
                None => errs.push(format!("{cve}: unexpected answer")),
            },
            Err(e) => errs.push(e),
        }
    }
    if !todo.is_empty() && errs.len() == todo.len() {
        return Err(errs.join("; "));
    }
    let scored = out.tags.values().filter(|t| t.as_str() != NO_SCORE).count();
    out.note = format!("Severity known for {scored} of {} bugs. {NOTICE}", cves.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_newest_cvss() {
        let v31 = serde_json::json!({"vulnerabilities": [{"cve": {"id": "CVE-1", "metrics": {
            "cvssMetricV31": [{"cvssData": {"baseScore": 9.8, "baseSeverity": "CRITICAL"}}],
            "cvssMetricV2": [{"cvssData": {"baseScore": 10.0}, "baseSeverity": "HIGH"}]
        }}}]});
        assert_eq!(severity(&v31).unwrap(), "9.8 CRITICAL");
        let v2 = serde_json::json!({"vulnerabilities": [{"cve": {"metrics": {"cvssMetricV2": [{"cvssData": {"baseScore": 7.5}, "baseSeverity": "HIGH"}]}}}]});
        assert_eq!(severity(&v2).unwrap(), "7.5 HIGH");
        let none = serde_json::json!({"vulnerabilities": [{"cve": {"metrics": {}}}]});
        assert_eq!(severity(&none).unwrap(), "no score yet");
        assert!(severity(&serde_json::json!({})).is_none());
        // A CVE NVD hasn't published yet: 200 with an empty list.
        let empty = serde_json::json!({"resultsPerPage": 0, "startIndex": 0, "totalResults": 0, "vulnerabilities": []});
        assert_eq!(severity(&empty).as_deref(), Some(NO_SCORE));
        let no_metrics = serde_json::json!({"vulnerabilities": [{"cve": {"id": "CVE-2"}}]});
        assert_eq!(severity(&no_metrics).as_deref(), Some(NO_SCORE));
    }

    #[test]
    fn unscored_bugs_dont_block_the_rest() {
        let cves: Vec<String> = (1..=7).map(|i| format!("CVE-2026-{i}")).collect();
        let mut known = std::collections::BTreeMap::new();
        for c in &cves[..4] {
            known.insert(c.clone(), NO_SCORE.to_string());
        }
        known.insert(cves[4].clone(), "9.8 CRITICAL".into());
        let t = todo(&cves, &known);
        assert_eq!(t.len(), PER_RUN);
        assert_eq!(t[0], &cves[5], "never-asked bugs go first");
        assert_eq!(t[1], &cves[6]);
        assert!(!t.contains(&&cves[4]), "a scored bug isn't asked again");
    }
}
