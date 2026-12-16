//! The palette that the user makes from two colours.
//!
//! The engine works out the rest of it, so that what it checks is what the app
//! shows. Contrast is measured as WCAG 2 does: the relative luminance of the
//! lighter colour plus 0.05, divided by that of the darker one plus 0.05.

use goober_protocol::settings::{LowContrast, PaletteCheck, PaletteColors};

use super::SettingsError;
use crate::settings_registry::Rgb;

/// For everything that has to be read.
const TEXT: f64 = 4.5;
/// For lines and dots.
const SHAPE: f64 = 3.0;

pub(super) fn check_texts(base: &str, track: &str) -> Result<PaletteCheck, SettingsError> {
    Ok(check(Rgb::parse(base)?, Rgb::parse(track)?))
}

fn check(base: Rgb, track: Rgb) -> PaletteCheck {
    let rgb = |hex: u32| {
        let [_, r, g, b] = hex.to_be_bytes();
        Rgb([r, g, b])
    };
    let dark = luminance(base) < 0.2;
    let (ink, far, waiting) = if dark {
        (rgb(0xf3f3f5), rgb(0x000000), rgb(0xffc65c))
    } else {
        (rgb(0x1b1d22), rgb(0xffffff), rgb(0xa85800))
    };
    let ground = mix(base, far, 0.35);
    let card = mix(base, ink, 0.05);
    let soft = mix(base, ink, 0.66);

    let pairs = [
        (("ink", ink), ("ground", ground), TEXT),
        (("ink", ink), ("panel", base), TEXT),
        (("ink", ink), ("card", card), TEXT),
        (("ink_soft", soft), ("ground", ground), TEXT),
        (("ink_soft", soft), ("panel", base), TEXT),
        (("ink_soft", soft), ("card", card), TEXT),
        (("track", track), ("panel", base), SHAPE),
        (("waiting", waiting), ("panel", base), SHAPE),
    ];
    let too_low = pairs.into_iter().filter_map(|(front, back, needed)| {
        let ratio = contrast(front.1, back.1);
        (ratio < needed).then(|| LowContrast {
            front: front.0.to_owned(),
            back: back.0.to_owned(),
            ratio: (ratio * 100.0).floor() / 100.0,
            needed,
        })
    });
    PaletteCheck {
        too_low: too_low.collect(),
        colors: PaletteColors {
            ground: ground.to_string(),
            panel: base.to_string(),
            card: card.to_string(),
            raised: mix(base, ink, 0.14).to_string(),
            edge: mix(base, ink, 0.16).to_string(),
            ink: ink.to_string(),
            ink_soft: soft.to_string(),
            track: track.to_string(),
            waiting: waiting.to_string(),
        },
    }
}

/// So much of `b` in `a`, from 0 to 1.
fn mix(a: Rgb, b: Rgb, share: f64) -> Rgb {
    let part = |at: usize| {
        let mixed = f64::from(a.0[at]) * (1.0 - share) + f64::from(b.0[at]) * share;
        // Between two bytes, so it is one.
        mixed.round() as u8
    };
    Rgb([part(0), part(1), part(2)])
}

fn luminance(color: Rgb) -> f64 {
    let [r, g, b] = color.0.map(|part| {
        let part = f64::from(part) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_registry::find;

    fn rgb(text: &str) -> Rgb {
        Rgb::parse(text).expect("a colour")
    }

    fn low(base: &str, track: &str) -> Vec<(String, String)> {
        let check = check(rgb(base), rgb(track));
        let low = check.too_low.into_iter();
        low.map(|it| (it.front, it.back)).collect()
    }

    /// Values that others have published for these pairs.
    #[test]
    fn contrast_is_the_one_of_wcag() {
        for (a, b, ratio) in [
            ("#000000", "#ffffff", 21.0),
            ("#ffffff", "#ffffff", 1.0),
            ("#777777", "#ffffff", 4.478),
            ("#767676", "#ffffff", 4.542),
            ("#ff0000", "#ffffff", 3.998),
            ("#0000ff", "#ffffff", 8.592),
        ] {
            let (one, other) = (contrast(rgb(a), rgb(b)), contrast(rgb(b), rgb(a)));
            assert!((one - ratio).abs() < 0.002, "{a} on {b}: {one}");
            assert_eq!(one, other);
        }
    }

    #[test]
    fn the_palette_to_start_from_can_be_read() {
        let default = |key| find(key).expect("a setting").default();
        let (base, track) = (default("look.own_base"), default("look.own_track"));
        let text = |value: &serde_json::Value| value.as_str().expect("a colour").to_owned();
        assert_eq!(low(&text(&base), &text(&track)), []);
        // A light one works too.
        assert_eq!(low("#fbfbfc", "#2a63c4"), []);
    }

    #[test]
    fn what_cannot_be_read_is_named() {
        let pair = |front: &str, back: &str| (front.to_owned(), back.to_owned());
        assert_eq!(low("#1c1a22", "#1c1a22"), [pair("track", "panel")]);
        assert_eq!(low("#fbfbfc", "#fff7d0"), [pair("track", "panel")]);
        // Neither white nor black stands out from a grey in the middle.
        let grey = low("#808080", "#000000");
        assert!(grey.contains(&pair("ink_soft", "panel")), "{grey:?}");
        let shown = check(rgb("#1c1a22"), rgb("#1c1a22"));
        assert_eq!(shown.too_low[0].ratio, 1.0);
        assert_eq!(shown.colors.panel, "#1c1a22");
        assert_eq!(shown.colors.ground, "#121116");
    }
}
