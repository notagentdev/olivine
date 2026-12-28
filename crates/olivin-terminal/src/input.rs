// Ported from NotTerm (MIT), crates/notterm-terminal/src/input.rs.

/// Keyboard modifiers for terminal input conversion.
#[derive(Clone, Debug, Default)]
pub struct KeyModifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    /// Platform key (Cmd on macOS, Win on Windows/Linux)
    pub platform: bool,
}

/// A key event for terminal input conversion.
/// Framework-agnostic representation — convert from your UI framework's key events.
#[derive(Clone, Debug)]
pub struct KeyEvent {
    /// Key name (e.g. "a", "enter", "left", "f1")
    pub key: String,
    /// The character produced by the key, if any
    pub key_char: Option<String>,
    pub modifiers: KeyModifiers,
}

/// Convert a key event to terminal input bytes.
///
/// `app_cursor_mode`: When true, arrow keys send SS3 sequences (\x1bOA) instead of CSI (\x1b[A).
/// This should be true when the terminal is in application cursor keys mode (DECCKM),
/// which is used by applications like less, vim, htop, etc.
pub fn key_to_bytes(event: &KeyEvent, app_cursor_mode: bool) -> Option<Vec<u8>> {
    key_to_bytes_with_options(event, app_cursor_mode, false)
}

/// Convert a key event to terminal input bytes with terminal input settings.
pub fn key_to_bytes_with_options(event: &KeyEvent, app_cursor_mode: bool, option_as_meta: bool) -> Option<Vec<u8>> {
    let mods = &event.modifiers;

    if option_as_meta
        && mods.alt
        && !mods.control
        && !mods.platform
        && let Some(bytes) = option_meta_bytes(event)
    {
        return Some(bytes);
    }

    // Handle Ctrl+key combinations for letters (produces control characters)
    if mods.control && !mods.shift && !mods.alt && !mods.platform {
        let key = event.key.as_str();
        if let Some(c) = key.chars().next()
            && key.len() == 1
            && c.is_ascii_alphabetic()
        {
            let ctrl_char = (c.to_ascii_lowercase() as u8) - b'a' + 1;
            return Some(vec![ctrl_char]);
        }
    }

    // Ctrl with punctuation produces the remaining C0 controls. Without this,
    // Ctrl+[ would fall through to the single-character fallback below and type
    // a literal "[" instead of sending Esc — which is what agents and anything
    // vim-flavoured actually read it as.
    if mods.control && !mods.alt && !mods.platform {
        let control_byte = match event.key.as_str() {
            "[" => Some(0x1b),
            "\\" => Some(0x1c),
            "]" => Some(0x1d),
            "^" | "6" => Some(0x1e),
            "_" | "/" | "-" => Some(0x1f),
            "@" | "2" | "space" => Some(0x00),
            "?" => Some(0x7f),
            _ => None,
        };
        if let Some(byte) = control_byte {
            return Some(vec![byte]);
        }
    }

    // Handle Tab with modifiers
    if event.key.as_str() == "tab" {
        if mods.shift {
            // Shift+Tab (backtab)
            return Some(b"\x1b[Z".to_vec());
        }
        return Some(b"\t".to_vec());
    }

    // Handle Enter/Return with modifiers
    // Shift+Enter sends literal newline (for multi-line input in apps like Claude Code)
    // Regular Enter sends carriage return (submit)
    match event.key.as_str() {
        "enter" | "return" | "kp_enter" => {
            if mods.shift {
                return Some(b"\n".to_vec());
            }
            return Some(b"\r".to_vec());
        }
        _ => {}
    }

    // macOS-specific: Cmd+Arrow for line navigation
    // Cmd+Left = Ctrl+A (start of line), Cmd+Right = Ctrl+E (end of line)
    #[cfg(target_os = "macos")]
    if mods.platform && !mods.alt && !mods.control {
        match event.key.as_str() {
            "left" => return Some(vec![0x01]),
            "right" => return Some(vec![0x05]),
            "up" => return Some(b"\x1b[1;5A".to_vec()),
            "down" => return Some(b"\x1b[1;5B".to_vec()),
            "backspace" => return Some(vec![0x15]),
            _ => {}
        }
    }

    // macOS-specific: Option+Arrow for word navigation (readline sequences)
    // Option+Left = ESC b (word back), Option+Right = ESC f (word forward)
    #[cfg(target_os = "macos")]
    if mods.alt && !mods.platform && !mods.control {
        match event.key.as_str() {
            "left" => return Some(b"\x1bb".to_vec()),
            "right" => return Some(b"\x1bf".to_vec()),
            "backspace" => return Some(vec![0x17]),
            _ => {}
        }
    }

    // Calculate modifier code for CSI sequences
    // 1 = none, 2 = Shift, 3 = Alt, 4 = Shift+Alt, 5 = Ctrl, 6 = Shift+Ctrl, 7 = Alt+Ctrl, 8 = Shift+Alt+Ctrl
    let modifier_code =
        1 + (if mods.shift { 1 } else { 0 }) + (if mods.alt { 2 } else { 0 }) + (if mods.control { 4 } else { 0 });

    // Handle arrow keys with modifiers
    // In application cursor mode (DECCKM): use SS3 sequences (\x1bOA)
    // In normal mode: use CSI sequences (\x1b[A)
    // With modifiers: always use CSI 1;mod X format
    match event.key.as_str() {
        "up" | "down" | "right" | "left" => {
            let arrow_char = match event.key.as_str() {
                "up" => 'A',
                "down" => 'B',
                "right" => 'C',
                "left" => 'D',
                _ => return None,
            };
            if modifier_code > 1 {
                // Modifiers always use CSI format
                return Some(format!("\x1b[1;{}{}", modifier_code, arrow_char).into_bytes());
            }
            // No modifiers: use SS3 in app cursor mode, CSI otherwise
            if app_cursor_mode {
                return Some(format!("\x1bO{}", arrow_char).into_bytes());
            }
            return Some(format!("\x1b[{}", arrow_char).into_bytes());
        }
        _ => {}
    }

    // If the platform provides `key_char`, the UI framework will also deliver it via the
    // text-input (InputHandler) path. To avoid double-sending characters, let the InputHandler
    // handle all text-producing keystrokes.
    if event.key_char.is_some() {
        return None;
    }

    // Handle other special keys (with modifier support for some)
    match event.key.as_str() {
        "backspace" => return Some(b"\x7f".to_vec()),
        "escape" => return Some(b"\x1b".to_vec()),
        "home" => {
            if modifier_code > 1 {
                return Some(format!("\x1b[1;{}H", modifier_code).into_bytes());
            }
            return Some(b"\x1b[H".to_vec());
        }
        "end" => {
            if modifier_code > 1 {
                return Some(format!("\x1b[1;{}F", modifier_code).into_bytes());
            }
            return Some(b"\x1b[F".to_vec());
        }
        "pageup" => return Some(b"\x1b[5~".to_vec()),
        "pagedown" => return Some(b"\x1b[6~".to_vec()),
        "insert" => return Some(b"\x1b[2~".to_vec()),
        "delete" => return Some(b"\x1b[3~".to_vec()),
        "f1" => return Some(b"\x1bOP".to_vec()),
        "f2" => return Some(b"\x1bOQ".to_vec()),
        "f3" => return Some(b"\x1bOR".to_vec()),
        "f4" => return Some(b"\x1bOS".to_vec()),
        "f5" => return Some(b"\x1b[15~".to_vec()),
        "f6" => return Some(b"\x1b[17~".to_vec()),
        "f7" => return Some(b"\x1b[18~".to_vec()),
        "f8" => return Some(b"\x1b[19~".to_vec()),
        "f9" => return Some(b"\x1b[20~".to_vec()),
        "f10" => return Some(b"\x1b[21~".to_vec()),
        "f11" => return Some(b"\x1b[23~".to_vec()),
        "f12" => return Some(b"\x1b[24~".to_vec()),
        _ => {}
    }

    // Single character keys as fallback
    let key = event.key.as_str();
    if key.len() == 1 {
        log::info!("Using key string: {:?}", key);
        return Some(key.as_bytes().to_vec());
    }

    log::warn!("No input generated for key: {:?}", event.key);
    None
}

/// Kitty keyboard protocol flags a program pushed (`CSI > flags u`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KittyKeyboard {
    /// Flag 1: keys that are ambiguous in legacy encoding (Esc, Ctrl/Alt
    /// combinations, modified Enter/Tab/Backspace) are sent as `CSI u`.
    pub disambiguate: bool,
    /// Flag 2: repeats and releases are reported too (`:2` / `:3` after the
    /// modifiers). Programs such as herdr track held keys by their releases.
    pub report_event_types: bool,
    /// Flag 4: a key sent as `CSI u` also names its shifted key and the key of the base layout.
    pub report_alternate_keys: bool,
    /// Flag 8: every key is sent as an escape code, text keys and unmodified
    /// Enter, Tab and Backspace included (no text is sent on its own).
    pub report_all_keys: bool,
    /// Flag 16 (with 8): text keys carry the text they type as a third field.
    pub report_associated_text: bool,
}

/// What happened to a key, as kitty's event types (flag 2) tell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

/// Convert a key event under the kitty keyboard protocol
/// (<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>). Keys the protocol
/// leaves as in legacy mode (text, unmodified cursor keys) fall back to
/// [`key_to_bytes`]; with no flags set this is exactly the legacy encoding.
/// Cmd combinations stay legacy, they are the app's shortcuts.
pub fn key_to_bytes_kitty(event: &KeyEvent, app_cursor_mode: bool, kitty: KittyKeyboard) -> Option<Vec<u8>> {
    key_action_to_bytes_kitty(event, app_cursor_mode, kitty, KeyAction::Press)
}

/// [`key_to_bytes_kitty`] for a press, repeat or release, as kitty encodes
/// them (its `key_encoding.c`). Releases are sent only with flag 2: plain
/// text keys report their release although their press went as text,
/// unmodified Enter/Tab/Backspace report none unless flag 8 is set. Under
/// flag 8 text keys are escape codes too, so the caller must not also send
/// their text.
pub fn key_action_to_bytes_kitty(
    event: &KeyEvent,
    app_cursor_mode: bool,
    kitty: KittyKeyboard,
    action: KeyAction,
) -> Option<Vec<u8>> {
    let mods = &event.modifiers;
    let release = action == KeyAction::Release;
    if release && !kitty.report_event_types {
        return None;
    }
    if !(kitty.disambiguate || kitty.report_event_types || kitty.report_all_keys) || mods.platform {
        return if release { None } else { key_to_bytes(event, app_cursor_mode) };
    }
    // gpui reports no Shift for a key without an upper case: it gives the character Shift makes
    // instead (`!` for Shift+1, on the US layout). Such a symbol goes back onto its key.
    let shift_base = single_char(event.key.as_str()).filter(|_| !mods.shift).and_then(us_base);
    let implied_shift = shift_base.is_some();
    let modifier = 1 + u8::from(mods.shift || implied_shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.control);
    // Second field: the modifiers, plus `:2`/`:3` for repeats and releases.
    let field = match action {
        KeyAction::Repeat if kitty.report_event_types => Some(format!("{modifier}:2")),
        KeyAction::Release => Some(format!("{modifier}:3")),
        _ => (modifier > 1).then(|| modifier.to_string()),
    };
    let csi = |number: &dyn std::fmt::Display, end: char| match &field {
        Some(field) => format!("\x1b[{number};{field}{end}").into_bytes(),
        None => format!("\x1b[{number}{end}").into_bytes(),
    };
    let legacy = || if release { None } else { key_to_bytes(event, app_cursor_mode) };
    let key = event.key.as_str();

    // Enter, Tab and Backspace keep their legacy bytes when unmodified, so a
    // shell stays usable if a program dies without popping the mode.
    let legacy_unless_modified = match key {
        "enter" | "return" | "kp_enter" => Some(13),
        "tab" => Some(9),
        "backspace" => Some(127),
        _ => None,
    };
    if let Some(code) = legacy_unless_modified {
        if modifier > 1 || kitty.report_all_keys {
            return Some(csi(&code, 'u'));
        }
        return legacy();
    }
    if key == "escape" {
        return Some(csi(&27, 'u'));
    }

    let tilde = match key {
        "insert" => Some(2),
        "delete" => Some(3),
        "pageup" => Some(5),
        "pagedown" => Some(6),
        // F3 is `CSI 13 ~`: `CSI R` would read as a cursor position report.
        "f3" => Some(13),
        "f5" => Some(15),
        "f6" => Some(17),
        "f7" => Some(18),
        "f8" => Some(19),
        "f9" => Some(20),
        "f10" => Some(21),
        "f11" => Some(23),
        "f12" => Some(24),
        _ => None,
    };
    if let Some(number) = tilde {
        return Some(csi(&number, '~'));
    }
    let lettered = match key {
        "up" => Some('A'),
        "down" => Some('B'),
        "right" => Some('C'),
        "left" => Some('D'),
        "home" => Some('H'),
        "end" => Some('F'),
        "f1" => Some('P'),
        "f2" => Some('Q'),
        "f4" => Some('S'),
        _ => None,
    };
    if let Some(end) = lettered {
        return match &field {
            Some(field) => Some(format!("\x1b[1;{field}{end}").into_bytes()),
            None => legacy(),
        };
    }

    // Text keys with Ctrl or Alt, every text key under flag 8, and every text
    // key's release: the unshifted key's code point.
    let base = if key == "space" { " " } else { key };
    let mut chars = base.chars();
    if let (Some(key_ch), None) = (chars.next(), chars.next()) {
        let ch = shift_base.unwrap_or(key_ch);
        // An Option combination that composes a character (å) types it, as
        // without the protocol.
        let alt_composes = mods.alt && event.key_char.as_deref().is_some_and(|text| text != base);
        if release || kitty.report_all_keys || mods.control || (mods.alt && !alt_composes) {
            let typed = event.key_char.as_deref().filter(|_| !mods.alt).and_then(single_char);
            // The key is the symbol Shift makes: the symbol is the shifted key, and there is no text otherwise.
            let typed = typed.or_else(|| implied_shift.then_some(key_ch));
            // A layout without ASCII letters: gpui names the key after the ASCII layout under it (`key`) and
            // gives the letter of the layout as the typed text. That letter is the key, `key` the base layout's.
            let (code, base_layout) = match typed.map(lower) {
                Some(letter) if !letter.is_ascii() && ch.is_ascii() => (letter, Some(ch)),
                _ => (lower(ch), None),
            };
            let code = alternates(code, base_layout, typed, mods.shift || implied_shift, kitty.report_alternate_keys);
            // Flag 16: the typed text as code points, `;`-separated from
            // the modifiers (kitty's serialize()). Releases type nothing.
            let text = event
                .key_char
                .as_deref()
                .filter(|_| kitty.report_all_keys && kitty.report_associated_text && !release)
                .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                .map(|text| text.chars().map(|c| (c as u32).to_string()).collect::<Vec<_>>().join(":"));
            return Some(match (text, &field) {
                (Some(text), Some(field)) => format!("\x1b[{code};{field};{text}u").into_bytes(),
                (Some(text), None) => format!("\x1b[{code};;{text}u").into_bytes(),
                (None, _) => csi(&code, 'u'),
            });
        }
    }
    legacy()
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn lower(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

/// The key a US layout needs Shift for to type `ch`: `'1'` for `'!'`, `'`'` for `'~'`.
fn us_base(ch: char) -> Option<char> {
    if ch == '~' {
        return Some('`');
    }
    const ROWS: [(&str, &str); 2] = [("1234567890", "!@#$%^&*()"), ("-=[]\\;',./", "_+{}|:\"<>?")];
    ROWS.iter().find_map(|(keys, shifted)| {
        let index = shifted.chars().position(|symbol| symbol == ch)?;
        keys.chars().nth(index)
    })
}

/// The key field of `CSI u`: `code`, and with flag 4 `code:shifted:base`, `code:shifted` or `code::base`.
fn alternates(code: char, base_layout: Option<char>, typed: Option<char>, shift: bool, report: bool) -> String {
    let code_number = u32::from(code);
    if !report {
        return code_number.to_string();
    }
    // gpui keeps shift only for keys with an upper case; for others it gives the shifted character as the key.
    let shifted = typed
        .filter(|typed| shift && *typed != code)
        .or_else(|| code.to_uppercase().next().filter(|upper| shift && *upper != code));
    match (shifted, base_layout) {
        (Some(shifted), Some(base)) => format!("{code_number}:{}:{}", u32::from(shifted), u32::from(base)),
        (Some(shifted), None) => format!("{code_number}:{}", u32::from(shifted)),
        (None, Some(base)) => format!("{code_number}::{}", u32::from(base)),
        (None, None) => code_number.to_string(),
    }
}

fn option_meta_bytes(event: &KeyEvent) -> Option<Vec<u8>> {
    let text = if event.key.len() == 1 { event.key.as_str() } else { event.key_char.as_deref()? };

    if text.chars().any(|c| c.is_control()) {
        return None;
    }

    let mut bytes = Vec::with_capacity(text.len() + 1);
    bytes.push(0x1b);
    bytes.extend_from_slice(text.as_bytes());
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(key: &str, key_char: Option<&str>, alt: bool) -> KeyEvent {
        KeyEvent {
            key: key.to_string(),
            key_char: key_char.map(str::to_string),
            modifiers: KeyModifiers { alt, ..Default::default() },
        }
    }

    fn ctrl_event(key: &str) -> KeyEvent {
        KeyEvent {
            key: key.to_string(),
            key_char: None,
            modifiers: KeyModifiers { control: true, ..Default::default() },
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn platform_navigation_uses_readline_controls() {
        for (key, expected) in [
            ("left", "\x01"),
            ("right", "\x05"),
            ("up", "\x1b[1;5A"),
            ("down", "\x1b[1;5B"),
            ("backspace", "\x15"),
            ("x", "x"),
        ] {
            let mut input = event(key, None, false);
            input.modifiers.platform = true;
            assert_eq!(key_to_bytes(&input, false).unwrap(), expected.as_bytes());
        }
    }

    #[test]
    fn modified_home_and_end_encode_the_modifier() {
        for (key, expected) in [("home", "\x1b[1;5H"), ("end", "\x1b[1;5F")] {
            assert_eq!(key_to_bytes(&ctrl_event(key), true).unwrap(), expected.as_bytes());
        }
    }

    #[test]
    fn non_text_keys_fall_back_without_meta_prefixing_control_text() {
        let kitty = KittyKeyboard { disambiguate: true, ..Default::default() };
        assert_eq!(key_to_bytes_kitty(&event("x", None, false), false, kitty), Some(vec![b'x']));
        assert_eq!(key_to_bytes_with_options(&event("enter", Some("\r"), true), false, true), Some(vec![b'\r']));
    }

    #[test]
    fn legacy_special_keys_send_terminal_sequences() {
        for (key, expected) in [
            ("enter", "\r"),
            ("return", "\r"),
            ("kp_enter", "\r"),
            ("tab", "\t"),
            ("escape", "\x1b"),
            ("backspace", "\x7f"),
            ("home", "\x1b[H"),
            ("end", "\x1b[F"),
            ("pageup", "\x1b[5~"),
            ("pagedown", "\x1b[6~"),
            ("delete", "\x1b[3~"),
            ("insert", "\x1b[2~"),
            ("f1", "\x1bOP"),
            ("f2", "\x1bOQ"),
            ("f3", "\x1bOR"),
            ("f4", "\x1bOS"),
            ("f5", "\x1b[15~"),
            ("f6", "\x1b[17~"),
            ("f7", "\x1b[18~"),
            ("f8", "\x1b[19~"),
            ("f9", "\x1b[20~"),
            ("f10", "\x1b[21~"),
            ("f11", "\x1b[23~"),
            ("f12", "\x1b[24~"),
        ] {
            assert_eq!(key_to_bytes(&event(key, None, false), false).as_deref(), Some(expected.as_bytes()), "{key}");
        }
        assert_eq!(key_to_bytes(&with_mods("tab", None, true, false, false), false).unwrap(), b"\x1b[Z");
    }

    #[test]
    fn application_mode_changes_only_unmodified_arrow_sequences() {
        for (key, suffix) in [("up", 'A'), ("down", 'B'), ("right", 'C'), ("left", 'D')] {
            for (app, prefix) in [(false, '['), (true, 'O')] {
                assert_eq!(
                    key_to_bytes(&event(key, None, false), app).unwrap(),
                    format!("\x1b{prefix}{suffix}").as_bytes()
                );
                assert_eq!(key_to_bytes(&ctrl_event(key), app).unwrap(), format!("\x1b[1;5{suffix}").as_bytes());
            }
        }
    }

    #[test]
    fn ctrl_bracket_sends_escape() {
        assert_eq!(key_to_bytes(&ctrl_event("["), false), Some(vec![0x1b]));
    }

    #[test]
    fn ctrl_punctuation_sends_c0_controls() {
        for (key, byte) in [("\\", 0x1cu8), ("]", 0x1d), ("6", 0x1e), ("-", 0x1f), ("space", 0x00), ("?", 0x7f)] {
            assert_eq!(key_to_bytes(&ctrl_event(key), false), Some(vec![byte]), "ctrl-{key}");
        }
    }

    #[test]
    fn ctrl_letters_still_send_their_control_char() {
        assert_eq!(key_to_bytes(&ctrl_event("c"), false), Some(vec![0x03]));
        assert_eq!(key_to_bytes(&ctrl_event("d"), false), Some(vec![0x04]));
    }

    #[test]
    fn option_as_meta_prefixes_printable_key_with_escape() {
        let bytes = key_to_bytes_with_options(&event("x", Some("≈"), true), false, true);
        assert_eq!(bytes, Some(b"\x1bx".to_vec()));
    }

    #[test]
    fn option_as_meta_ignores_plain_text_when_disabled() {
        let bytes = key_to_bytes_with_options(&event("x", Some("x"), true), false, false);
        assert_eq!(bytes, None);
    }

    #[test]
    fn option_as_meta_does_not_change_non_alt_key() {
        let bytes = key_to_bytes_with_options(&event("x", Some("x"), false), false, true);
        assert_eq!(bytes, None);
    }

    const DISAMBIGUATE: KittyKeyboard = KittyKeyboard {
        disambiguate: true,
        report_event_types: false,
        report_alternate_keys: false,
        report_all_keys: false,
        report_associated_text: false,
    };
    /// herdr's flags without 4: 1 + 2.
    const EVENT_TYPES: KittyKeyboard = KittyKeyboard {
        disambiguate: true,
        report_event_types: true,
        report_alternate_keys: false,
        report_all_keys: false,
        report_associated_text: false,
    };
    /// herdr in prefix mode: 1 + 2 + 4 + 8 + 16.
    const ALL_KEYS_WITH_TEXT: KittyKeyboard = KittyKeyboard {
        disambiguate: true,
        report_event_types: true,
        report_alternate_keys: false,
        report_all_keys: true,
        report_associated_text: true,
    };

    #[test]
    fn kitty_report_all_keys_sends_text_keys_as_escape_codes() {
        let n = with_mods("n", Some("n"), false, false, false);
        assert_eq!(kitty_action(&n, ALL_KEYS_WITH_TEXT, KeyAction::Press).as_deref(), Some("\x1b[110;;110u"));
        assert_eq!(kitty_action(&n, ALL_KEYS_WITH_TEXT, KeyAction::Repeat).as_deref(), Some("\x1b[110;1:2;110u"));
        assert_eq!(kitty_action(&n, ALL_KEYS_WITH_TEXT, KeyAction::Release).as_deref(), Some("\x1b[110;1:3u"));
        let shift_n = with_mods("n", Some("N"), true, false, false);
        assert_eq!(kitty_action(&shift_n, ALL_KEYS_WITH_TEXT, KeyAction::Press).as_deref(), Some("\x1b[110;2;78u"));
        let space = with_mods("space", Some(" "), false, false, false);
        assert_eq!(kitty_action(&space, ALL_KEYS_WITH_TEXT, KeyAction::Press).as_deref(), Some("\x1b[32;;32u"));
        // Flag 8 without 16: the key alone. Control keys carry no text.
        let no_text = KittyKeyboard { report_associated_text: false, ..ALL_KEYS_WITH_TEXT };
        assert_eq!(kitty_action(&n, no_text, KeyAction::Press).as_deref(), Some("\x1b[110u"));
        assert_eq!(kitty_action(&ctrl_event("b"), ALL_KEYS_WITH_TEXT, KeyAction::Press).as_deref(), Some("\x1b[98;5u"));
        let enter = with_mods("enter", Some("\n"), false, false, false);
        assert_eq!(kitty_action(&enter, ALL_KEYS_WITH_TEXT, KeyAction::Press).as_deref(), Some("\x1b[13u"));
    }

    fn kitty_action(event: &KeyEvent, flags: KittyKeyboard, action: KeyAction) -> Option<String> {
        key_action_to_bytes_kitty(event, false, flags, action).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    #[test]
    fn kitty_event_types_report_repeats_and_releases() {
        let ctrl_b = ctrl_event("b");
        assert_eq!(kitty_action(&ctrl_b, EVENT_TYPES, KeyAction::Press).as_deref(), Some("\x1b[98;5u"));
        assert_eq!(kitty_action(&ctrl_b, EVENT_TYPES, KeyAction::Repeat).as_deref(), Some("\x1b[98;5:2u"));
        assert_eq!(kitty_action(&ctrl_b, EVENT_TYPES, KeyAction::Release).as_deref(), Some("\x1b[98;5:3u"));
        // Without flag 2 a repeat is a press again and releases stay quiet.
        assert_eq!(kitty_action(&ctrl_b, DISAMBIGUATE, KeyAction::Repeat).as_deref(), Some("\x1b[98;5u"));
        assert_eq!(kitty_action(&ctrl_b, DISAMBIGUATE, KeyAction::Release), None);
        assert_eq!(kitty_action(&ctrl_b, KittyKeyboard::default(), KeyAction::Release), None);
    }

    #[test]
    fn kitty_event_types_text_enter_and_cursor_keys() {
        // Text presses go as text; their releases are reported (kitty does).
        let a = with_mods("a", Some("a"), false, false, false);
        assert_eq!(kitty_action(&a, EVENT_TYPES, KeyAction::Press), None);
        assert_eq!(kitty_action(&a, EVENT_TYPES, KeyAction::Release).as_deref(), Some("\x1b[97;1:3u"));
        let shift_a = with_mods("a", Some("A"), true, false, false);
        assert_eq!(kitty_action(&shift_a, EVENT_TYPES, KeyAction::Release).as_deref(), Some("\x1b[97;2:3u"));
        // Unmodified Enter keeps legacy bytes and reports no release.
        let enter = with_mods("enter", None, false, false, false);
        assert_eq!(kitty_action(&enter, EVENT_TYPES, KeyAction::Press).as_deref(), Some("\r"));
        assert_eq!(kitty_action(&enter, EVENT_TYPES, KeyAction::Release), None);
        let all = KittyKeyboard { report_all_keys: true, ..EVENT_TYPES };
        assert_eq!(kitty_action(&enter, all, KeyAction::Release).as_deref(), Some("\x1b[13;1:3u"));
        // Cursor keys: legacy press, CSI 1;1:x for repeat and release.
        let up = with_mods("up", None, false, false, false);
        assert_eq!(kitty_action(&up, EVENT_TYPES, KeyAction::Press).as_deref(), Some("\x1b[A"));
        assert_eq!(kitty_action(&up, EVENT_TYPES, KeyAction::Repeat).as_deref(), Some("\x1b[1;1:2A"));
        assert_eq!(kitty_action(&up, EVENT_TYPES, KeyAction::Release).as_deref(), Some("\x1b[1;1:3A"));
        assert_eq!(
            kitty_action(&with_mods("escape", None, false, false, false), EVENT_TYPES, KeyAction::Release).as_deref(),
            Some("\x1b[27;1:3u")
        );
        // Cmd shortcuts belong to the app: no release either.
        let mut cmd_c = with_mods("c", Some("c"), false, false, false);
        cmd_c.modifiers.platform = true;
        assert_eq!(kitty_action(&cmd_c, EVENT_TYPES, KeyAction::Release), None);
    }

    fn with_mods(key: &str, key_char: Option<&str>, shift: bool, alt: bool, control: bool) -> KeyEvent {
        KeyEvent {
            key: key.to_string(),
            key_char: key_char.map(str::to_string),
            modifiers: KeyModifiers { shift, alt, control, platform: false },
        }
    }

    fn kitty(event: &KeyEvent, flags: KittyKeyboard) -> Option<String> {
        key_to_bytes_kitty(event, false, flags).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    #[test]
    fn kitty_without_flags_is_the_legacy_encoding() {
        let none = KittyKeyboard::default();
        assert_eq!(kitty(&ctrl_event("c"), none).as_deref(), Some("\x03"));
        assert_eq!(kitty(&with_mods("enter", None, true, false, false), none).as_deref(), Some("\n"));
        assert_eq!(kitty(&with_mods("escape", None, false, false, false), none).as_deref(), Some("\x1b"));
    }

    #[test]
    fn kitty_disambiguates_escape_and_control_keys() {
        assert_eq!(kitty(&with_mods("escape", None, false, false, false), DISAMBIGUATE).as_deref(), Some("\x1b[27u"));
        assert_eq!(kitty(&ctrl_event("c"), DISAMBIGUATE).as_deref(), Some("\x1b[99;5u"));
        assert_eq!(kitty(&ctrl_event("["), DISAMBIGUATE).as_deref(), Some("\x1b[91;5u"));
        assert_eq!(kitty(&with_mods("a", None, true, false, true), DISAMBIGUATE).as_deref(), Some("\x1b[97;6u"));
        assert_eq!(kitty(&ctrl_event("space"), DISAMBIGUATE).as_deref(), Some("\x1b[32;5u"));
    }

    #[test]
    fn kitty_keeps_unmodified_enter_tab_backspace_legacy() {
        for (key, legacy, all) in
            [("enter", "\r", "\x1b[13u"), ("tab", "\t", "\x1b[9u"), ("backspace", "\x7f", "\x1b[127u")]
        {
            let event = with_mods(key, None, false, false, false);
            assert_eq!(kitty(&event, DISAMBIGUATE).as_deref(), Some(legacy), "{key}");
            let all_keys = KittyKeyboard { report_all_keys: true, ..DISAMBIGUATE };
            assert_eq!(kitty(&event, all_keys).as_deref(), Some(all), "{key} with flag 8");
        }
        assert_eq!(kitty(&with_mods("enter", None, true, false, false), DISAMBIGUATE).as_deref(), Some("\x1b[13;2u"));
        assert_eq!(kitty(&with_mods("tab", None, true, false, false), DISAMBIGUATE).as_deref(), Some("\x1b[9;2u"));
    }

    #[test]
    fn kitty_modified_cursor_and_function_keys() {
        assert_eq!(kitty(&with_mods("left", None, false, true, false), DISAMBIGUATE).as_deref(), Some("\x1b[1;3D"));
        assert_eq!(kitty(&with_mods("up", None, false, false, false), DISAMBIGUATE).as_deref(), Some("\x1b[A"));
        assert_eq!(kitty(&with_mods("f3", None, false, false, false), DISAMBIGUATE).as_deref(), Some("\x1b[13~"));
        assert_eq!(kitty(&with_mods("f1", None, false, false, true), DISAMBIGUATE).as_deref(), Some("\x1b[1;5P"));
        assert_eq!(kitty(&with_mods("delete", None, true, false, false), DISAMBIGUATE).as_deref(), Some("\x1b[3;2~"));
    }

    #[test]
    fn kitty_leaves_text_and_composing_option_keys_to_text_input() {
        assert_eq!(kitty(&with_mods("a", Some("a"), false, false, false), DISAMBIGUATE), None);
        assert_eq!(kitty(&with_mods("a", Some("A"), true, false, false), DISAMBIGUATE), None);
        assert_eq!(kitty(&with_mods("a", Some("å"), false, true, false), DISAMBIGUATE), None);
        assert_eq!(kitty(&with_mods("a", Some("a"), false, true, false), DISAMBIGUATE).as_deref(), Some("\x1b[97;3u"));
    }

    #[test]
    fn alternate_keys_name_the_shifted_key_and_the_base_layout_key() {
        let flags = KittyKeyboard { report_alternate_keys: true, ..ALL_KEYS_WITH_TEXT };
        let press = |event| kitty_action(&event, flags, KeyAction::Press);
        let shift_a = with_mods("a", Some("A"), true, false, false);
        assert_eq!(press(shift_a).as_deref(), Some("\x1b[97:65;2;65u"));
        let ctrl_shift = with_mods("a", None, true, false, true);
        assert_eq!(press(ctrl_shift).as_deref(), Some("\x1b[97:65;6u"));
        // A Russian layout: the key types ы where the ASCII layout has s.
        let cyrillic = with_mods("s", Some("ы"), false, false, false);
        assert_eq!(press(cyrillic).as_deref(), Some("\x1b[1099::115;;1099u"));
        let shifted = with_mods("s", Some("Ы"), true, false, false);
        assert_eq!(press(shifted).as_deref(), Some("\x1b[1099:1067:115;2;1067u"));
        let plain = with_mods("n", Some("n"), false, false, false);
        assert_eq!(press(plain).as_deref(), Some("\x1b[110;;110u"));
        // Without flag 4 no alternates.
        let shift_a = with_mods("a", Some("A"), true, false, false);
        assert_eq!(kitty_action(&shift_a, ALL_KEYS_WITH_TEXT, KeyAction::Press).as_deref(), Some("\x1b[97;2;65u"));
    }

    #[test]
    fn a_shifted_symbol_goes_back_on_its_key() {
        // gpui gives `!` as the key of Shift+1 and drops the Shift with it.
        let flags = KittyKeyboard {
            disambiguate: true,
            report_event_types: false,
            report_alternate_keys: true,
            report_all_keys: true,
            report_associated_text: false,
        };
        let press = |event| kitty_action(&event, flags, KeyAction::Press);
        assert_eq!(press(with_mods("!", Some("!"), false, false, false)).as_deref(), Some("\x1b[49:33;2u"));
        assert_eq!(press(with_mods("@", Some("@"), false, false, false)).as_deref(), Some("\x1b[50:64;2u"));
        assert_eq!(press(with_mods("?", Some("?"), false, false, false)).as_deref(), Some("\x1b[47:63;2u"));
        assert_eq!(press(with_mods("~", Some("~"), false, false, false)).as_deref(), Some("\x1b[96:126;2u"));
        // A key that needs no Shift keeps its own code.
        assert_eq!(press(with_mods("1", Some("1"), false, false, false)).as_deref(), Some("\x1b[49u"));
        // Ctrl+Shift+1 has no text on macOS, only the shifted key.
        assert_eq!(press(with_mods("!", None, false, false, true)).as_deref(), Some("\x1b[49:33;6u"));
        // The Shift is in the modifiers even without flag 4.
        assert_eq!(kitty(&with_mods("!", None, false, false, true), DISAMBIGUATE).as_deref(), Some("\x1b[49;6u"));
        // A printable key goes through text input exactly once. A platform that
        // supplies no text takes the key-string fallback instead.
        let legacy = KittyKeyboard::default();
        assert_eq!(kitty(&with_mods("!", Some("!"), false, false, false), legacy), None);
        assert_eq!(kitty(&with_mods("!", None, false, false, false), legacy).as_deref(), Some("!"));
    }
}
