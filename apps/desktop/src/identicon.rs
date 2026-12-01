//! Stable visual cues for public identity fingerprints. Trust decisions use the full fingerprint.
use gpui::{prelude::*, *};
use sha2::{Digest, Sha256};

const SIDE: usize = 7;
const HALF: usize = SIDE.div_ceil(2);
const TILES: usize = SIDE * HALF;
const PAPER: u32 = 0xf6f3eb;
const BACKGROUNDS: [u32; 8] = [
    0xffe6c6, 0xf6eeb2, 0xd7ebbe, 0xc8eadb, 0xc9e9ef, 0xdce6ff, 0xe9daf7, 0xf8dbe2,
];
const PALETTES: [[u32; 2]; 8] = [
    [0x234f62, 0xab6737],
    [0x554575, 0x36827a],
    [0x2d587a, 0xa65569],
    [0x76435b, 0x597c91],
    [0x345f56, 0xa1673a],
    [0x654b39, 0x4d7896],
    [0x424e76, 0x9b6b32],
    [0x58446b, 0x86743d],
];

#[derive(Debug, PartialEq, Eq)]
struct Pattern {
    cells: [u8; TILES],
    colors: [u32; 2],
    background: u32,
}

impl Pattern {
    fn from_fingerprint(value: &str) -> Option<Self> {
        let canonical = mooseoft_app::parse_fingerprint(value).ok()?;
        let digest = Sha256::new()
            .chain_update(b"Mooseoft Encrypter identicon v1\0")
            .chain_update(canonical.as_bytes())
            .finalize();

        // Rank the 28 independent cells. Lighting half keeps every silhouette legible.
        // Break ties by position so that the same key looks identical on every platform.
        let mut positions: [usize; TILES] = std::array::from_fn(|i| i);
        positions.sort_unstable_by_key(|&i| (digest[i], i));
        let mut cells = [0; TILES];
        for &i in &positions[..7] {
            cells[i] = 1;
        }
        for &i in &positions[7..14] {
            cells[i] = 2;
        }
        Some(Self {
            cells,
            colors: PALETTES[usize::from(digest[TILES]) % PALETTES.len()],
            background: BACKGROUNDS[usize::from(digest[TILES + 1]) % BACKGROUNDS.len()],
        })
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let unit = bounds.size.width / (SIDE + 2) as f32;
        for row in 0..SIDE {
            for col in 0..SIDE {
                let half_col = col.min(SIDE - 1 - col);
                let shade = self.cells[row * HALF + half_col];
                if shade != 0 {
                    let origin =
                        bounds.origin + point(unit * (col + 1) as f32, unit * (row + 1) as f32);
                    window.paint_quad(fill(
                        Bounds::new(origin, size(unit, unit)),
                        rgb(self.colors[usize::from(shade - 1)]),
                    ));
                }
            }
        }
    }
}

pub(crate) fn identicon(fingerprint: &str) -> Div {
    div()
        .flex_none()
        .size(px(27.))
        .rounded_md()
        .bg(rgb(PAPER))
        .when_some(Pattern::from_fingerprint(fingerprint), |tile, pattern| {
            tile.bg(rgb(pattern.background)).child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| pattern.paint(bounds, window),
                )
                .size_full(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{BACKGROUNDS, PALETTES, Pattern};
    use crate::ui::grouped;

    const FINGERPRINT: &str = "2acd97b0e978ff4bf0d38a5503e97d26d1585c38dd4485bae4bb14601ca69f20";

    #[test]
    fn v1_pattern_is_stable_across_display_formats() {
        let pattern = Pattern::from_fingerprint(FINGERPRINT).unwrap();
        assert_eq!(
            pattern.cells,
            [
                0, 2, 0, 0, 1, 0, 1, 1, 2, 2, 2, 2, 0, 0, 2, 1, 1, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 1
            ]
        );
        assert_eq!(pattern.colors, [0x2d587a, 0xa65569]);
        assert_eq!(pattern.background, 0xd7ebbe);
        let mut other = FINGERPRINT.to_owned();
        other.pop();
        other.push('7');
        let other = Pattern::from_fingerprint(&other).unwrap();
        assert_eq!(pattern.colors, other.colors);
        assert_eq!(other.background, 0xdce6ff);
        assert_eq!(
            Pattern::from_fingerprint(&grouped(FINGERPRINT).to_uppercase()),
            Some(pattern)
        );
    }

    #[test]
    fn both_inks_have_at_least_three_to_one_contrast_on_every_background() {
        fn luminance(color: u32) -> f64 {
            let linear = |channel: u32| {
                let value = f64::from(channel & 0xff) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color >> 16) + 0.7152 * linear(color >> 8) + 0.0722 * linear(color)
        }

        for background in BACKGROUNDS {
            for ink in PALETTES.into_iter().flatten() {
                let contrast = (luminance(background) + 0.05) / (luminance(ink) + 0.05);
                assert!(
                    contrast >= 3.0,
                    "Ink #{ink:06x} on #{background:06x} has {contrast:.2}:1 contrast"
                );
            }
        }
    }

    #[test]
    fn every_digit_contributes_and_incomplete_input_has_no_pattern() {
        let original = Pattern::from_fingerprint(FINGERPRINT).unwrap();
        for (i, digit) in FINGERPRINT.char_indices() {
            let mut changed = FINGERPRINT.to_owned();
            changed.replace_range(i..i + 1, if digit == '0' { "1" } else { "0" });
            assert_ne!(
                original.cells,
                Pattern::from_fingerprint(&changed).unwrap().cells
            );
        }
        assert!(Pattern::from_fingerprint(&FINGERPRINT[..63]).is_none());
        assert!(Pattern::from_fingerprint(&"x".repeat(64)).is_none());
    }
}
