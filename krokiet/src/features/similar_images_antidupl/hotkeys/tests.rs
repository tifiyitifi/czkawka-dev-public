use super::parse::chord_from_event;
use super::{Action, CaptureError, Chord, HotkeyMap};
#[test]
fn the_default_map_uses_one_to_six() {
    let map = HotkeyMap::default();
    assert_eq!(map.chord(Action::DeleteLeft).unwrap().format(), "1");
    assert_eq!(map.chord(Action::ReplaceLeft).unwrap().format(), "6");
}

#[test]
fn settings_round_trip_keeps_cleared_actions_clear() {
    let mut map = HotkeyMap::default();
    map.clear(Action::DeleteLeft);
    map.assign(Action::DeleteRight, Chord::parse("Ctrl+Shift+2").unwrap()).unwrap();
    let text = map.to_settings();
    let decoded = HotkeyMap::from_settings(&text);
    assert!(decoded.chord(Action::DeleteLeft).is_none());
    assert_eq!(decoded.chord(Action::DeleteRight).unwrap().format(), "Ctrl+Shift+2");
    assert_eq!(decoded.chord(Action::DeleteBoth).unwrap().format(), "3");
}

#[test]
fn duplicate_and_reserved_chords_are_rejected() {
    let mut map = HotkeyMap::default();
    assert_eq!(map.assign(Action::DeleteLeft, Chord::parse("2").unwrap()), Err(CaptureError::Used(Action::DeleteRight)));
    assert_eq!(map.assign(Action::DeleteLeft, Chord::parse("Ctrl+Z").unwrap()), Err(CaptureError::Reserved));
    assert_eq!(map.assign(Action::DeleteLeft, Chord::parse("Ctrl+0").unwrap()), Err(CaptureError::Reserved));
    assert_eq!(map.assign(Action::DeleteLeft, Chord::parse("Up").unwrap()), Err(CaptureError::Reserved));
}

#[test]
fn event_normalization_handles_shifted_digits_and_letters() {
    let chord = chord_from_event("!", false, true, false).unwrap();
    assert_eq!(chord.format(), "Shift+1");
    let chord = chord_from_event("A", true, true, false).unwrap();
    assert_eq!(chord.format(), "Ctrl+Shift+A");
    assert_eq!(chord_from_event("a", false, false, false), Err(CaptureError::NeedsModifier));
    assert_eq!(chord_from_event("\u{11}", true, false, false).unwrap().format(), "Ctrl+Q");
    assert_eq!(chord_from_event("\u{11}", true, false, true), Err(CaptureError::Invalid));
}

#[test]
fn slint_function_and_navigation_keys_use_their_names() {
    assert_eq!(chord_from_event("\u{F704}", false, false, false).unwrap().format(), "F1");
    assert_eq!(chord_from_event("\u{F71B}", true, false, false).unwrap().format(), "Ctrl+F24");
    assert_eq!(chord_from_event("\u{F700}", false, false, false), Err(CaptureError::Reserved));
    assert_eq!(chord_from_event("\u{000a}", false, false, false), Err(CaptureError::Reserved));
    assert_eq!(chord_from_event("\u{F72C}", false, false, false), Err(CaptureError::Reserved));
    assert_eq!(chord_from_event(" ", false, false, false).unwrap().key, "space");
}

#[test]
fn invalid_settings_fall_back_to_defaults() {
    let map = HotkeyMap::from_settings("delete_left=nope;delete_right=2");
    assert_eq!(map.chord(Action::DeleteLeft).unwrap().format(), "1");
    assert_eq!(map.chord(Action::DeleteRight).unwrap().format(), "2");
}
