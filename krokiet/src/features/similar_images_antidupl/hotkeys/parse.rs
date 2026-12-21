use super::{CaptureError, Chord};
pub(super) fn display_key(key: &str) -> String {
    match key {
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "enter" => "Enter".to_string(),
        "escape" | "esc" => "Esc".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "delete" => "Delete".to_string(),
        "backspace" => "Backspace".to_string(),
        key if key.len() == 1 => key.to_uppercase(),
        key => key.to_uppercase(),
    }
}

pub(super) fn normalize_key(value: &str) -> Option<String> {
    let lower = value.to_lowercase();
    match lower.as_str() {
        "up" | "down" | "left" | "right" | "pageup" | "pagedown" | "home" | "end" | "enter" | "escape" | "esc" | "tab" | "space" | "delete" | "backspace" => Some(lower),
        _ => {
            let is_function_key = lower
                .strip_prefix('f')
                .is_some_and(|digits| digits.parse::<u8>().is_ok_and(|number| (1..=24).contains(&number)));
            if (lower.len() == 1 && lower.chars().all(|character| character.is_ascii_alphanumeric())) || is_function_key {
                Some(lower)
            } else {
                None
            }
        }
    }
}

pub(super) fn is_reserved(chord: &Chord) -> bool {
    let key = chord.key.as_str();
    if matches!(
        key,
        "up" | "down" | "left" | "right" | "pageup" | "pagedown" | "home" | "end" | "enter" | "escape" | "esc" | "tab" | "delete" | "backspace"
    ) {
        return true;
    }
    if key == "0" {
        return true;
    }
    chord.ctrl && !chord.shift && !chord.alt && matches!(key, "z" | "y" | "a" | "c")
}

// Slint delivers navigation and function keys as single private-use characters.
fn special_key(character: char) -> Option<String> {
    let named = match character {
        '\u{0008}' => "backspace",
        '\u{0009}' => "tab",
        '\u{000a}' => "enter",
        '\u{001b}' => "escape",
        '\u{007f}' => "delete",
        '\u{0020}' => "space",
        '\u{F700}' => "up",
        '\u{F701}' => "down",
        '\u{F702}' => "left",
        '\u{F703}' => "right",
        '\u{F729}' => "home",
        '\u{F72B}' => "end",
        '\u{F72C}' => "pageup",
        '\u{F72D}' => "pagedown",
        '\u{F704}'..='\u{F71B}' => return Some(format!("f{}", u32::from(character) - 0xF703)),
        _ => return None,
    };
    Some(named.to_string())
}

pub(super) fn chord_from_event(text: &str, ctrl: bool, shift: bool, alt: bool) -> Result<Chord, CaptureError> {
    if text.is_empty() {
        return Err(CaptureError::Invalid);
    }
    let mut ctrl = ctrl;
    let key = if text.chars().count() == 1 {
        let character = text.chars().next().expect("one character");
        if let Some(key) = special_key(character) {
            key
        } else if character.is_ascii_alphanumeric() {
            character.to_ascii_lowercase().to_string()
        } else if character.is_ascii_control() {
            let byte = character as u8;
            if !ctrl || shift || alt {
                return Err(CaptureError::Invalid);
            }
            if (1..=26).contains(&byte) {
                ctrl = true;
                char::from(b'a' + byte - 1).to_string()
            } else {
                return Err(CaptureError::Invalid);
            }
        } else if shift {
            shifted_digit(character).ok_or(CaptureError::Invalid)?
        } else {
            return Err(CaptureError::Invalid);
        }
    } else if text.len() <= 3 && text.to_ascii_lowercase().starts_with('f') {
        let key = text.to_lowercase();
        if key
            .strip_prefix('f')
            .is_some_and(|digits| digits.parse::<u8>().is_ok_and(|number| (1..=24).contains(&number)))
        {
            key
        } else {
            return Err(CaptureError::Invalid);
        }
    } else {
        return Err(CaptureError::Invalid);
    };
    if key.len() == 1 && key.chars().all(|character| character.is_ascii_alphabetic()) && !ctrl && !shift && !alt {
        return Err(CaptureError::NeedsModifier);
    }
    let chord = Chord { ctrl, shift, alt, key };
    if is_reserved(&chord) {
        return Err(CaptureError::Reserved);
    }
    Ok(chord)
}

fn shifted_digit(character: char) -> Option<String> {
    let digit = match character {
        '!' => '1',
        '@' => '2',
        '#' => '3',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        ')' => '0',
        _ => return None,
    };
    Some(digit.to_string())
}
