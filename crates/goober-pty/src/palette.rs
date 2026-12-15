//! Colours: the defaults reported to programs, and cell colour conversion.

use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

use crate::screen::ScreenColor;

const ANSI: [u32; 16] = [
    0x1d1f21, 0xcc6666, 0xb5bd68, 0xf0c674, 0x81a2be, 0xb294bb, 0x8abeb7, 0xc5c8c6, 0x666666,
    0xd54e53, 0xb9ca4a, 0xe7c547, 0x7aa6da, 0xc397d8, 0x70c0b1, 0xeaeaea,
];
const FOREGROUND: u32 = 0xd8d8d8;
const BACKGROUND: u32 = 0x181818;

/// The colour reported for `index` when the program has not changed it.
///
/// Programs ask mainly to tell a dark background from a light one. These are
/// fixed dark defaults until the app has a theme to pass in.
pub(crate) fn default_color(index: usize) -> Rgb {
    const BG: usize = NamedColor::Background as usize;
    match index {
        0..=15 => rgb(ANSI[index]),
        16..=231 => {
            let level = |step: usize| if step == 0 { 0 } else { (step * 40 + 55) as u8 };
            let n = index - 16;
            Rgb {
                r: level(n / 36),
                g: level(n / 6 % 6),
                b: level(n % 6),
            }
        }
        232..=255 => {
            let grey = ((index - 232) * 10 + 8) as u8;
            Rgb {
                r: grey,
                g: grey,
                b: grey,
            }
        }
        BG => rgb(BACKGROUND),
        _ => rgb(FOREGROUND),
    }
}

fn rgb(hex: u32) -> Rgb {
    let [_, r, g, b] = hex.to_be_bytes();
    Rgb { r, g, b }
}

pub(crate) fn screen_color(color: Color) -> ScreenColor {
    match color {
        Color::Indexed(index) => ScreenColor::Indexed(index),
        Color::Spec(Rgb { r, g, b }) => ScreenColor::Rgb(r, g, b),
        Color::Named(named) => match named as usize {
            index @ 0..=15 => ScreenColor::Indexed(index as u8),
            _ => ScreenColor::Default,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_palette_matches_xterm() {
        let hex = |i| {
            let Rgb { r, g, b } = default_color(i);
            u32::from_be_bytes([0, r, g, b])
        };
        assert_eq!(hex(16), 0x000000);
        assert_eq!(hex(196), 0xff0000);
        assert_eq!(hex(110), 0x87afd7);
        assert_eq!(hex(231), 0xffffff);
        assert_eq!(hex(232), 0x080808);
        assert_eq!(hex(255), 0xeeeeee);
        assert_eq!(hex(257), BACKGROUND);
    }
}
