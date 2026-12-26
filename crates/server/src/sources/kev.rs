//! CISA Known Exploited Vulnerabilities: bugs attackers use right now.
//! Ported from the World Dashboard. These go in the Cyber panel, not on the map.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, now_ms, parse_time, s};
use globe_core::model::SideItem;
use globe_core::text::clip;
use serde_json::Value;

pub const URL: &str = "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";
/// CISA's own mirror on GitHub (CC0), used when the main address fails.
pub const MIRROR: &str = "https://raw.githubusercontent.com/cisagov/kev-data/develop/known_exploited_vulnerabilities.json";

pub fn parse(raw: &Value, now: f64, days: f64, limit: usize) -> Vec<SideItem> {
    let mut rows: Vec<(f64, &Value)> = arr(raw, "vulnerabilities")
        .iter()
        .filter_map(|v| parse_time(&s(v, "dateAdded")).map(|t| (t, v)))
        .filter(|(t, _)| now - t <= days * 86_400_000.0)
        .collect();
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    rows.into_iter()
        .take(limit)
        .map(|(t, v)| {
            let cve = s(v, "cveID");
            let ransomware = s(v, "knownRansomwareCampaignUse") == "Known";
            SideItem {
                raw: crate::util::raw_json(v),
                id: format!("kev-{cve}"),
                kind: "cyber".into(),
                level: if ransomware { 2 } else { 1 },
                title: format!("{} {}", s(v, "vendorProject"), s(v, "product")),
                sub: format!("{cve}{}", if ransomware { " · used by ransomware gangs" } else { "" }),
                t,
                source: "CISA KEV".into(),
                link: if cve.starts_with("CVE-") { format!("https://nvd.nist.gov/vuln/detail/{cve}") } else { String::new() },
                detail: format!(
                    "What: {} in {} {}. Attackers are already using it, so CISA added it to its must-fix list on {}. What to do: {}",
                    s(v, "vulnerabilityName"),
                    s(v, "vendorProject"),
                    s(v, "product"),
                    s(v, "dateAdded"),
                    clip(&s(v, "requiredAction"), 200)
                ),
                ..Default::default()
            }
        })
        .collect()
}

/// The CVE ids in a KEV result, newest first.
pub fn cves(side: &[SideItem]) -> Vec<String> {
    side.iter().filter_map(|s| s.id.strip_prefix("kev-")).filter(|c| c.starts_with("CVE-")).map(String::from).collect()
}

/// The CVEs to look scores up for. Before the KEV list has ever loaded that is a failure, so
/// the score feeds try again soon and keep what they know, instead of resting on an empty answer.
pub fn wanted(store: &crate::state::Store) -> Result<Vec<String>, String> {
    let loaded = store.with(crate::sources::Id::Kev, |s| (s.updated_at > 0.0).then(|| cves(&s.out.side))).flatten();
    loaded.ok_or_else(|| "waiting for the KEV list, which hasn't loaded yet".into())
}

/// Fetched once a day (and never on a manual refresh), from CISA or its mirror.
pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let (raw, url) = fx.json_from(&[URL, MIRROR], crate::http::has_list("vulnerabilities")).await?;
    let side = parse(&raw, now_ms(), 14.0, 10);
    let note = if side.is_empty() { "No new exploited bugs in the last two weeks.".to_string() } else { String::new() };
    Ok(Out { side, note, url, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_this_week() {
        let raw = serde_json::json!({"vulnerabilities": [
            {"cveID": "CVE-2026-1", "vendorProject": "Acme", "product": "Router", "dateAdded": "2026-12-14", "knownRansomwareCampaignUse": "Known", "vulnerabilityName": "Bug", "requiredAction": "Patch it."},
            {"cveID": "CVE-2025-9", "vendorProject": "Old", "product": "Thing", "dateAdded": "2025-01-01"}
        ]});
        let now = crate::util::parse_time("2026-12-15T12:00:00Z").unwrap();
        let rows = parse(&raw, now, 7.0, 8);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].level, 2);
        assert_eq!(rows[0].link, "https://nvd.nist.gov/vuln/detail/CVE-2026-1");
        assert!(rows[0].raw.contains("Acme"));
        assert_eq!(cves(&rows), vec!["CVE-2026-1".to_string()]);
    }
}
