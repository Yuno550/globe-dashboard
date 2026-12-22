//! The page's theme for what the app draws itself (the WebGL Earth, the
//! close-up 3D map and the 2D overlay): the dark command look (the default)
//! or the light Atlas look. The page puts the class `atlas` on <html> before
//! the app starts (web/atlas.js); a new theme loads the page again, so the
//! answer is read once.
//!
//! Atlas colours are picked so text drawn on the map keeps WCAG AA contrast
//! (4.5:1) on its own background: dark ink on the pale land or on a white
//! halo, and on the white tag chips. `deepen` darkens a bright layer colour
//! until it reads on the light map.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

thread_local! {
    static ATLAS: Cell<Option<bool>> = const { Cell::new(None) };
    static DEEP: RefCell<HashMap<(String, u32), String>> = RefCell::new(HashMap::new());
}

/// Dark ink for names and readouts on the light map.
pub const INK: &str = "#1d232a";
/// Second ink: smaller, less important text (still AA on white and on the land).
pub const INK_2: &str = "#47515c";
/// The accent: flights, the picked item, home.
pub const ACCENT: &str = "#1f5fa8";
/// The accent as "r,g,b", for trails that fade.
pub const ACCENT_RGB: &str = "31,95,168";
/// Alerts.
pub const ALERT: &str = "#b3261e";
/// The halo drawn round names, so they read over the blue sea too.
pub const HALO: &str = "rgba(255,255,255,0.92)";
/// The white chips under tags and readouts.
pub const CHIP: &str = "rgba(255,255,255,0.95)";
/// The page colour (web/theme.css --nl-bg in Atlas).
pub const PAPER: [u8; 3] = [0xf4, 0xf2, 0xed];
/// About the lightest land the Earth shader paints in Atlas (gl.rs, land colour).
pub const LAND: [u8; 3] = [0xee, 0xec, 0xe4];

/// True when the page runs in the Atlas look.
pub fn atlas() -> bool {
    ATLAS.with(|c| {
        if let Some(v) = c.get() {
            return v;
        }
        let v = read_class();
        c.set(Some(v));
        v
    })
}

#[cfg(target_arch = "wasm32")]
fn read_class() -> bool {
    web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()).is_some_and(|e| e.class_list().contains("atlas"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read_class() -> bool {
    false
}

/// The dark-look colour, or the Atlas one.
pub fn pick<'a>(dark: &'a str, light: &'a str) -> &'a str {
    if atlas() {
        light
    } else {
        dark
    }
}

/// A layer colour that keeps at least `min` contrast on the light map (3.0 for
/// dots and lines, 4.5 for text): the same hue, darkened. In the dark look the
/// colour is returned as it is, borrowed, so the dark look's draw loops don't
/// allocate a string per item every frame.
pub fn deepen(col: &str, min: f64) -> Cow<'_, str> {
    if !atlas() {
        return Cow::Borrowed(col);
    }
    Cow::Owned(deepen_on(col, min, LAND))
}

/// `deepen` against a given background, in any look (also for tests).
pub fn deepen_on(col: &str, min: f64, bg: [u8; 3]) -> String {
    let key = (format!("{col}|{bg:?}"), (min * 100.0) as u32);
    if let Some(s) = DEEP.with(|d| d.borrow().get(&key).cloned()) {
        return s;
    }
    let out = match parse(col) {
        Some((mut rgb, a)) => {
            let mut k = 0;
            while contrast(rgb, bg) < min && k < 60 {
                rgb = [(rgb[0] as f64 * 0.92) as u8, (rgb[1] as f64 * 0.92) as u8, (rgb[2] as f64 * 0.92) as u8];
                k += 1;
            }
            if a >= 0.999 {
                format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
            } else {
                format!("rgba({},{},{},{a:.3})", rgb[0], rgb[1], rgb[2])
            }
        }
        None => col.to_string(),
    };
    DEEP.with(|d| {
        let mut d = d.borrow_mut();
        if d.len() > 256 {
            d.clear();
        }
        d.insert(key, out.clone());
    });
    out
}

/// Reads "#rgb", "#rrggbb", "rgb(r,g,b)" or "rgba(r,g,b,a)".
pub fn parse(col: &str) -> Option<([u8; 3], f64)> {
    let s = col.trim();
    if let Some(h) = s.strip_prefix('#') {
        let v: Vec<u8> = match h.len() {
            3 => h.chars().map(|c| u8::from_str_radix(&c.to_string(), 16).map(|x| x * 17)).collect::<Result<_, _>>().ok()?,
            6 => (0..3).map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16)).collect::<Result<_, _>>().ok()?,
            _ => return None,
        };
        return Some(([v[0], v[1], v[2]], 1.0));
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
    let p: Vec<f64> = inner.split(',').map(|x| x.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
    if p.len() < 3 {
        return None;
    }
    let c = |x: f64| x.clamp(0.0, 255.0) as u8;
    Some(([c(p[0]), c(p[1]), c(p[2])], p.get(3).copied().unwrap_or(1.0)))
}

/// WCAG relative luminance of an sRGB colour.
pub fn luminance(c: [u8; 3]) -> f64 {
    let ch = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

/// WCAG contrast ratio between two colours (1 to 21).
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(s: &str) -> [u8; 3] {
        parse(s).unwrap().0
    }

    #[test]
    fn reads_colours() {
        assert_eq!(parse("#fff"), Some(([255, 255, 255], 1.0)));
        assert_eq!(parse("#1f5fa8"), Some(([0x1f, 0x5f, 0xa8], 1.0)));
        assert_eq!(parse("rgba(54,220,255,0.5)"), Some(([54, 220, 255], 0.5)));
        assert_eq!(parse("rgb(1, 2, 3)"), Some(([1, 2, 3], 1.0)));
        assert_eq!(parse("tomato"), None);
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
        assert!((contrast([255, 255, 255], [255, 255, 255]) - 1.0).abs() < 1e-9);
    }

    /// The Atlas text drawn on the map and on its chips stays AA (4.5:1) on every
    /// background it can sit on: the page, the lightest land, the white halo and chip.
    #[test]
    fn atlas_canvas_text_is_aa() {
        let white = [255, 255, 255];
        for (name, ink) in [("ink", INK), ("ink 2", INK_2), ("accent", ACCENT), ("alert", ALERT)] {
            for (bg_name, bg) in [("page", PAPER), ("land", LAND), ("halo and chip", white)] {
                let c = contrast(rgb(ink), bg);
                assert!(c >= 4.5, "{name} on {bg_name}: {c:.2}");
            }
        }
        // White text on the accent (the picked flight's tag header).
        assert!(contrast(white, rgb(ACCENT)) >= 4.5);
    }

    /// Bright layer colours (made for the dark globe) are darkened until they read on the land.
    #[test]
    fn deepen_reaches_the_asked_contrast() {
        for col in ["#ffb547", "#36dcff", "#7dffb0", "#e8fbff", "#ffffff", "rgba(255,200,120,0.9)", "#ff4d5e"] {
            for min in [3.0, 4.5] {
                let d = deepen_on(col, min, LAND);
                let (c, _) = parse(&d).unwrap();
                assert!(contrast(c, LAND) >= min, "{col} → {d}: {:.2}", contrast(c, LAND));
            }
        }
        // A colour that already reads is kept.
        assert_eq!(deepen_on("#1d232a", 4.5, LAND), "#1d232a");
        // The see-through part stays.
        assert!(deepen_on("rgba(255,200,120,0.9)", 3.0, LAND).ends_with(",0.900)"));
    }

    #[test]
    fn dark_look_keeps_colours() {
        // Native tests never see the page: the dark look.
        assert!(!atlas());
        assert_eq!(deepen("#ffb547", 4.5), "#ffb547");
        // Borrowed, so the draw loops allocate nothing in the dark look.
        assert!(matches!(deepen("#ffb547", 4.5), Cow::Borrowed(_)));
        assert_eq!(pick("a", "b"), "a");
    }
}
