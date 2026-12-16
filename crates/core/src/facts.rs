//! Layer 1 of the Ask box: answers from bundled facts, with the source named.
//! No AI and no network: country facts from Natural Earth (public domain) and
//! city populations from the same project's populated places.

#[derive(Clone, Debug, Default)]
pub struct Country {
    pub name: String,
    pub iso3: String,
    pub capital: String,
    pub pop: u64,
    pub pop_year: u32,
    pub area_km2: f64,
    pub continent: String,
    pub region: String,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct City {
    pub name: String,
    pub country: String,
    pub pop: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    pub source: String,
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub countries: Vec<Country>,
    pub cities: Vec<City>,
}

pub const SOURCE: &str = "Natural Earth country data (public domain)";

fn key(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.strip_prefix("the ").map(str::to_string).unwrap_or(s)
}

impl Facts {
    /// `facts` is web/data/facts.txt; `cities` is web/data/cities.txt.
    pub fn parse(facts: &str, cities: &str) -> Facts {
        let countries = facts
            .lines()
            .filter_map(|l| {
                let c: Vec<&str> = l.split('|').collect();
                if c.len() < 8 {
                    return None;
                }
                let mut names: Vec<String> =
                    c.get(8).map(|n| n.split(';').map(key).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
                names.push(key(c[0]));
                Some(Country {
                    name: c[0].to_string(),
                    iso3: c[1].to_string(),
                    capital: c[2].to_string(),
                    pop: c[3].parse().ok()?,
                    pop_year: c[4].parse().unwrap_or(0),
                    area_km2: c[5].parse().unwrap_or(0.0),
                    continent: c[6].to_string(),
                    region: c[7].to_string(),
                    names,
                })
            })
            .collect();
        let cities = cities
            .lines()
            .filter_map(|l| {
                let c: Vec<&str> = l.split('|').collect();
                Some(City { name: c.first()?.to_string(), country: c.get(1)?.to_string(), pop: c.get(5)?.parse().ok()? })
            })
            .collect();
        Facts { countries, cities }
    }

    pub fn country(&self, q: &str) -> Option<&Country> {
        let k = key(q);
        if k.is_empty() {
            return None;
        }
        self.countries.iter().find(|c| c.names.iter().any(|n| *n == k)).or_else(|| {
            // "the united states of america" written a little differently.
            self.countries.iter().find(|c| k.len() >= 5 && key(&c.name).starts_with(&k))
        })
    }

    pub fn city(&self, q: &str) -> Option<&City> {
        let k = key(q);
        // Several cities share a name; the biggest is the likely one.
        self.cities.iter().filter(|c| key(&c.name) == k).max_by_key(|c| c.pop)
    }

    pub fn answer(&self, question: &str) -> Option<Answer> {
        let q = key(question);
        let q = q.as_str();
        let src_pop = |c: &Country| format!("{SOURCE}, population estimate for {}", c.pop_year);

        // Superlatives over the whole list.
        if (q.contains("most populous")
            || q.contains("most people")
            || q.contains("biggest population")
            || q.contains("largest population"))
            && q.contains("countr")
        {
            let c = self.countries.iter().max_by_key(|c| c.pop)?;
            return Some(Answer {
                text: format!("{} has the most people, about {}.", cap1(&the(&c.name)), people(c.pop)),
                source: src_pop(c),
            });
        }
        if (q.contains("biggest") || q.contains("largest")) && q.contains("countr") && !q.contains("population") {
            let c = self.countries.iter().max_by(|a, b| a.area_km2.total_cmp(&b.area_km2))?;
            return Some(Answer {
                text: format!("{} is the largest country, about {}.", cap1(&the(&c.name)), area(c.area_km2)),
                source: area_src(),
            });
        }

        // "which is bigger, france or spain" / "does japan have more people than germany".
        if let Some((a, b)) = pair(q) {
            if let (Some(x), Some(y)) = (self.country(a), self.country(b)) {
                if q.contains("people") || q.contains("populat") || q.contains("populous") {
                    let (hi, lo) = if x.pop >= y.pop { (x, y) } else { (y, x) };
                    return Some(Answer {
                        text: format!(
                            "{} has more people: about {} against {} in {}.",
                            cap1(&the(&hi.name)),
                            people(hi.pop),
                            people(lo.pop),
                            the(&lo.name)
                        ),
                        source: format!("{SOURCE}, population estimates for {}", hi.pop_year.max(lo.pop_year)),
                    });
                }
                if q.contains("bigger") || q.contains("larger") || q.contains("area") {
                    let (hi, lo) = if x.area_km2 >= y.area_km2 { (x, y) } else { (y, x) };
                    return Some(Answer {
                        text: format!(
                            "{} is bigger: about {} against {} for {}.",
                            cap1(&the(&hi.name)),
                            area(hi.area_km2),
                            area(lo.area_km2),
                            the(&lo.name)
                        ),
                        source: area_src(),
                    });
                }
            }
        }

        let topic = if q.contains("capital") {
            "capital"
        } else if q.contains("people")
            || q.contains("populat")
            || q.contains("live in")
            || q.contains("lives in")
            || q.contains("inhabitants")
        {
            "pop"
        } else if q.contains("how big") || q.contains("how large") || q.contains("area") || q.contains("size of") || q.contains("square") {
            "area"
        } else if q.contains("continent") || q.contains("region") {
            "continent"
        } else {
            return None;
        };
        let place = subject(q)?;
        if let Some(c) = self.country(&place) {
            return Some(match topic {
                "capital" if c.capital.is_empty() => {
                    Answer { text: format!("My bundled facts don't list a capital for {}.", the(&c.name)), source: SOURCE.into() }
                }
                "capital" => {
                    let many = c.capital.contains(" / ");
                    Answer {
                        text: if many {
                            format!("{} has more than one capital: {}.", cap1(&the(&c.name)), c.capital.replace(" / ", ", "))
                        } else {
                            format!("The capital of {} is {}.", the(&c.name), c.capital)
                        },
                        source: SOURCE.into(),
                    }
                }
                "pop" => Answer { text: format!("About {} people live in {}.", people(c.pop), the(&c.name)), source: src_pop(c) },
                "area" => Answer { text: format!("{} covers about {}.", cap1(&the(&c.name)), area(c.area_km2)), source: area_src() },
                _ => Answer { text: format!("{} is in {} ({}).", cap1(&the(&c.name)), c.continent, c.region), source: SOURCE.into() },
            });
        }
        if topic == "pop" {
            if let Some(city) = self.city(&place) {
                return Some(Answer {
                    text: format!("About {} people live in the {} area ({}).", people(city.pop), city.name, city.country),
                    source: "Natural Earth populated places (public domain), metro estimate".into(),
                });
            }
        }
        None
    }
}

/// "the United States of America", "the Netherlands", but "France".
fn the(name: &str) -> String {
    let n = name.to_lowercase();
    let wants = n.starts_with("united ")
        || n.contains("rep.")
        || n.contains("republic")
        || n.ends_with(" is.")
        || n.ends_with("islands")
        || ["netherlands", "philippines", "bahamas", "gambia", "maldives", "comoros", "seychelles"].contains(&n.as_str());
    if wants {
        format!("the {name}")
    } else {
        name.to_string()
    }
}

fn cap1(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn area_src() -> String {
    format!("Measured from the {SOURCE} outline; official totals that count inland water can be a little higher")
}

/// The place a question is about: the words after "of", "in" or "is".
fn subject(q: &str) -> Option<String> {
    let q = q.trim_end_matches(" right now").trim_end_matches(" today").trim_end_matches(" country").trim_end_matches(" located");
    for sep in [
        " capital of ",
        " population of ",
        " area of ",
        " size of ",
        " people in ",
        " live in ",
        " lives in ",
        " living in ",
        " of ",
        " in ",
        " is ",
    ] {
        if let Some(i) = q.rfind(sep) {
            let r = q[i + sep.len()..].trim();
            let r = r.trim_end_matches(" in").trim_end_matches(" on");
            if !r.is_empty() {
                return Some(r.to_string());
            }
        }
    }
    // "japan population", "france capital", "how big is brazil" handled above; "brazil size".
    for tail in [" population", " capital", " area", " size", "s population", "s capital"] {
        if let Some(r) = q.strip_suffix(tail) {
            let r = r.trim_start_matches("what is ").trim_start_matches("what s ").trim_start_matches("whats ");
            return Some(r.trim().to_string());
        }
    }
    None
}

/// Two places in "X or Y" / "X than Y" / "X vs Y" questions.
fn pair(q: &str) -> Option<(&str, &str)> {
    for sep in [" or ", " than ", " vs ", " versus ", " compared to "] {
        if let Some((a, b)) = q.split_once(sep) {
            let a = a.rsplit([',']).next().unwrap_or(a);
            let a = a
                .rsplit(" bigger ")
                .next()
                .and_then(|s| s.rsplit(" larger ").next())
                .and_then(|s| s.rsplit(" is ").next())
                .and_then(|s| s.rsplit(" does ").next())
                .unwrap_or(a);
            let a = a.split(" have ").next().unwrap_or(a).split(" has ").next().unwrap_or(a);
            let a = a.trim_start_matches("which ").trim_start_matches("is ").trim_start_matches("does ").trim_start_matches("do ").trim();
            let b = b.trim_end_matches(" by area").trim_end_matches(" in area").trim_end_matches(" by population").trim();
            if !a.is_empty() && !b.is_empty() {
                return Some((a, b));
            }
        }
    }
    None
}

/// 328239523 -> "328 million"; 38964 -> "39,000".
pub fn people(n: u64) -> String {
    let f = n as f64;
    if f >= 1e9 {
        format!("{:.2} billion", f / 1e9)
    } else if f >= 1e8 {
        format!("{:.0} million", f / 1e6)
    } else if f >= 1e6 {
        format!("{:.1} million", f / 1e6)
    } else if f >= 1e4 {
        thousands((f / 1000.0).round() as u64 * 1000)
    } else {
        thousands(n)
    }
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// km² with square miles after it.
pub fn area(km2: f64) -> String {
    let mi2 = km2 / 2.589_988;
    let one = |v: f64| {
        if v >= 1e6 {
            format!("{:.1} million", v / 1e6)
        } else if v >= 1e4 {
            thousands(((v / 1000.0).round() * 1000.0) as u64)
        } else {
            thousands(v.round() as u64)
        }
    };
    format!("{} km² ({} sq mi)", one(km2), one(mi2))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACTS: &str = "France|FRA|Paris|67059887|2019|635045|Europe|Western Europe|French Republic\n\
Japan|JPN|Tokyo|126264931|2019|370099|Asia|Eastern Asia|\n\
South Africa|ZAF|Bloemfontein / Cape Town / Pretoria|58558270|2019|1221652|Africa|Southern Africa|\n\
United States of America|USA|Washington, D.C.|328239523|2019|9439416|North America|Northern America|america;u.s;united states;us;usa\n";
    const CITIES: &str = "Tokyo|Japan|Tokyo|35.687|139.749|35676000\nParis|France|Ile-de-France|48.866|2.333|11236000\n";

    fn f() -> Facts {
        Facts::parse(FACTS, CITIES)
    }

    #[test]
    fn the_us_population_question_from_the_spec() {
        let a = f().answer("how many people are in the u.s").unwrap();
        assert_eq!(a.text, "About 328 million people live in the United States of America.");
        assert!(a.source.contains("Natural Earth") && a.source.contains("2019"));
        assert_eq!(f().answer("What is the population of the United States?").unwrap().text, a.text);
    }

    #[test]
    fn capitals_areas_and_comparisons() {
        assert_eq!(f().answer("what is the capital of France").unwrap().text, "The capital of France is Paris.");
        assert!(f().answer("capital of south africa").unwrap().text.contains("more than one capital"));
        assert!(f().answer("how big is japan").unwrap().text.starts_with("Japan covers about 370,000 km²"));
        assert!(f().answer("which is bigger, france or japan").unwrap().text.starts_with("France is bigger"));
        assert!(f().answer("does japan have more people than france").unwrap().text.starts_with("Japan has more people"));
        assert!(f().answer("what continent is japan in").unwrap().text.contains("Asia"));
        assert!(f().answer("how many people live in tokyo").unwrap().text.contains("35.7 million"));
        assert!(f().answer("most populous country").unwrap().text.starts_with("The United States of America"));
    }

    #[test]
    fn unknown_questions_get_no_answer() {
        assert_eq!(f().answer("why is the sky blue"), None);
        assert_eq!(f().answer("population of atlantis"), None);
    }

    #[test]
    fn the_bundled_file_answers_everyday_questions() {
        let f = Facts::parse(include_str!("../../../web/data/facts.txt"), include_str!("../../../web/data/cities.txt"));
        assert!(f.countries.len() > 200);
        let us = f.answer("how many people are in the us").unwrap();
        assert!(us.text.contains("328 million"), "{}", us.text);
        assert_eq!(f.answer("capital of the uk").unwrap().text, "The capital of the United Kingdom is London.");
        assert!(f.answer("how big is russia").unwrap().text.starts_with("Russia covers about"));
        assert!(f.answer("population of lagos").is_some());
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(people(1_397_715_000), "1.40 billion");
        assert_eq!(people(38_964), "39,000");
        assert_eq!(people(5_047_561), "5.0 million");
    }
}
