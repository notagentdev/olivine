//! Colours of the JSON Canvas format: the six presets and hex colours.

/// `0xRRGGBB` for a canvas colour spec, `None` for anything else.
///
/// A spec is a preset `"1"` to `"6"` (red, orange, yellow, green, cyan,
/// purple) or a hex colour such as `"#FF0000"` or `"#f00"`.
pub fn parse(spec: &str) -> Option<u32> {
    let Some(hex) = spec.strip_prefix('#') else {
        return preset(spec);
    };
    if hex.len() == 6 {
        return u32::from_str_radix(hex, 16).ok();
    }
    let [red, green, blue] = hex.as_bytes() else {
        return None;
    };
    let (red, green, blue) = (nibble(*red)?, nibble(*green)?, nibble(*blue)?);
    Some(red << 16 | green << 8 | blue)
}

fn preset(spec: &str) -> Option<u32> {
    Some(match spec {
        "1" => 0xFB464C,
        "2" => 0xE9973F,
        "3" => 0xE0DE71,
        "4" => 0x44CF6E,
        "5" => 0x53DFDD,
        "6" => 0xA882FF,
        _ => return None,
    })
}

/// One hex digit, doubled: a `#RGB` shorthand means `#RRGGBB`.
fn nibble(byte: u8) -> Option<u32> {
    Some((byte as char).to_digit(16)? * 0x11)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_the_six_canvas_colours() {
        let presets: Vec<Option<u32>> = ["1", "2", "3", "4", "5", "6"].iter().map(|spec| parse(spec)).collect();
        assert_eq!(presets, [0xFB464C, 0xE9973F, 0xE0DE71, 0x44CF6E, 0x53DFDD, 0xA882FF].map(Some).to_vec());
    }

    #[test]
    fn hex_colours_are_read_in_both_lengths() {
        assert_eq!(parse("#FF0000"), Some(0xFF0000));
        assert_eq!(parse("#084d2a"), Some(0x084D2A));
        assert_eq!(parse("#f00"), Some(0xFF0000));
        assert_eq!(parse("#0A0"), Some(0x00AA00));
    }

    #[test]
    fn garbage_is_no_colour() {
        for spec in ["", "7", "0", "red", "#", "#12", "#1234", "#12345", "#1234567", "#gggggg", "#F0F0F"] {
            assert_eq!(parse(spec), None, "{spec:?} is not a colour");
        }
    }
}
