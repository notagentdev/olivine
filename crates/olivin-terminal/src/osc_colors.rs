// Ported from NotTerm (MIT), crates/notterm-terminal/src/osc_colors.rs.

//! The fixed xterm palette and per-terminal defaults for OSC colour queries.

/// Host colours used to answer OSC 4/10/11/12, as packed `0xRRGGBB` values.
/// Colours explicitly set by the program override these defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OscPalette {
    pub ansi: [u32; 16],
    pub foreground: u32,
    pub background: u32,
    pub cursor: u32,
}

impl OscPalette {
    pub(crate) fn fallback(light: bool) -> Self {
        let (foreground, background, cursor) =
            if light { (0x333333, 0xffffff, 0x000000) } else { (0xcccccc, 0x1e1e1e, 0xaeafad) };
        Self {
            ansi: [
                0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666, 0xf14c4c,
                0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
            ],
            foreground,
            background,
            cursor,
        }
    }

    pub(crate) fn color(self, index: usize) -> u32 {
        match index {
            0..=15 => self.ansi.get(index).copied().unwrap_or(self.foreground),
            16..=255 => xterm_palette_color(index),
            257 => self.background,
            258 => self.cursor,
            _ => self.foreground,
        }
    }
}

/// The fixed part of the 256-colour palette: a 6×6×6 cube and 24 greys.
pub fn xterm_palette_color(index: usize) -> u32 {
    const LEVELS: [u32; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
    let level = |index| LEVELS.get(index).copied().unwrap_or_default();
    match index {
        16..=231 => {
            let i = index - 16;
            (level(i / 36) << 16) | (level((i / 6) % 6) << 8) | level(i % 6)
        }
        232..=255 => {
            let v = 8 + 10 * (index - 232) as u32;
            (v << 16) | (v << 8) | v
        }
        _ => 0,
    }
}

#[cfg(test)]
mod osc_colors_tests {
    use super::*;

    #[test]
    fn osc_indices_select_ansi_cube_and_host_defaults() {
        let palette = OscPalette::fallback(true);
        for (index, color) in [(1, 0xcd3131), (21, 0xff), (256, 0x333333), (257, 0xffffff), (258, 0), (999, 0x333333)] {
            assert_eq!(palette.color(index), color);
        }
        assert_eq!(xterm_palette_color(256), 0);
    }

    #[test]
    fn xterm_cube_and_greys() {
        for (index, color) in
            [(16, 0), (21, 0xff), (196, 0xff0000), (109, 0x87afaf), (231, 0xffffff), (232, 0x080808), (255, 0xeeeeee)]
        {
            assert_eq!(xterm_palette_color(index), color);
        }
        let distinct: std::collections::HashSet<_> = (16..=255).map(xterm_palette_color).collect();
        assert_eq!(distinct.len(), 240);
    }
}
