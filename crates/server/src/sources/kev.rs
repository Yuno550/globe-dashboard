//! CISA Known Exploited Vulnerabilities: bugs attackers use right now.
//! Ported from the World Dashboard. These go in the Cyber panel, not on the map.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, now_ms, parse_time, s};
use globe_core::model::SideItem;
use globe_core::text::clip;
use serde_json::Value;

pub const URL: &str = "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";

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

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let side = parse(&fx.json(URL).await?, now_ms(), 7.0, 8);
    let note = if side.is_empty() { "No new exploited bugs this week.".to_string() } else { String::new() };
    Ok(Out { side, note, ..Default::default() })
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
    }
}
