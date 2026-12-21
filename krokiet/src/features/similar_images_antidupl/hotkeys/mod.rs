use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use log::warn;
use slint::{ComponentHandle, Model, VecModel};

use crate::{AntiDuplCallabler, AntiDuplHotkeyRow, AntiDuplState, GuiState, MainWindow, Settings, flk};

mod parse;
#[cfg(test)]
mod tests;

use parse::{chord_from_event, display_key, is_reserved, normalize_key};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Action {
    DeleteLeft,
    DeleteRight,
    DeleteBoth,
    ReplaceRight,
    IgnorePair,
    ReplaceLeft,
}

pub(crate) const ACTIONS: [Action; 6] = [
    Action::DeleteLeft,
    Action::DeleteRight,
    Action::DeleteBoth,
    Action::ReplaceRight,
    Action::IgnorePair,
    Action::ReplaceLeft,
];

impl Action {
    fn id(self) -> &'static str {
        match self {
            Self::DeleteLeft => "delete_left",
            Self::DeleteRight => "delete_right",
            Self::DeleteBoth => "delete_both",
            Self::ReplaceRight => "replace_right",
            Self::IgnorePair => "ignore_pair",
            Self::ReplaceLeft => "replace_left",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        ACTIONS.into_iter().find(|action| action.id() == id)
    }

    fn label(self) -> String {
        match self {
            Self::DeleteLeft => flk!("antidupl_delete_left_text"),
            Self::DeleteRight => flk!("antidupl_delete_right_text"),
            Self::DeleteBoth => flk!("antidupl_delete_both_text"),
            Self::ReplaceRight => flk!("antidupl_replace_right_text"),
            Self::IgnorePair => flk!("antidupl_ignore_pair_text"),
            Self::ReplaceLeft => flk!("antidupl_replace_left_text"),
        }
    }

    fn dispatch(self, app: &MainWindow) {
        let callabler = app.global::<AntiDuplCallabler>();
        match self {
            Self::DeleteLeft => callabler.invoke_delete_left(),
            Self::DeleteRight => callabler.invoke_delete_right(),
            Self::DeleteBoth => callabler.invoke_delete_both(),
            Self::ReplaceRight => callabler.invoke_rename_right(),
            Self::IgnorePair => callabler.invoke_ignore_pair(),
            Self::ReplaceLeft => callabler.invoke_rename_left(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    ctrl: bool,
    shift: bool,
    alt: bool,
    key: String,
}

impl Chord {
    fn bare(key: &str) -> Self {
        Self {
            ctrl: false,
            shift: false,
            alt: false,
            key: key.to_string(),
        }
    }

    fn parse(value: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut key = None;
        for part in value.split('+') {
            match part.trim().to_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                "" => {}
                other => {
                    if key.is_some() {
                        return None;
                    }
                    key = normalize_key(other);
                }
            }
        }
        key.map(|key| Self { ctrl, shift, alt, key })
    }

    fn format(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        parts.push(display_key(&self.key));
        parts.join("+")
    }

    fn matches(&self, event: &Self) -> bool {
        self == event
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureError {
    Invalid,
    NeedsModifier,
    Reserved,
    Used(Action),
}

impl CaptureError {
    fn message(self) -> String {
        match self {
            Self::Invalid => flk!("antidupl_hotkeys_invalid_text"),
            Self::NeedsModifier => flk!("antidupl_hotkeys_modifier_text"),
            Self::Reserved => flk!("antidupl_hotkeys_conflict_reserved_text"),
            Self::Used(action) => flk!("antidupl_hotkeys_conflict_used_text", action = action.label()),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct HotkeyMap {
    map: HashMap<Action, Option<Chord>>,
}

impl Default for HotkeyMap {
    fn default() -> Self {
        let mut map = HashMap::new();
        map.insert(Action::DeleteLeft, Some(Chord::bare("1")));
        map.insert(Action::DeleteRight, Some(Chord::bare("2")));
        map.insert(Action::DeleteBoth, Some(Chord::bare("3")));
        map.insert(Action::ReplaceRight, Some(Chord::bare("4")));
        map.insert(Action::IgnorePair, Some(Chord::bare("5")));
        map.insert(Action::ReplaceLeft, Some(Chord::bare("6")));
        Self { map }
    }
}

impl HotkeyMap {
    pub(crate) fn from_settings(value: &str) -> Self {
        if value.trim().is_empty() {
            return Self::default();
        }
        let mut map = Self::default();
        for part in value.split(';') {
            let Some((id, chord)) = part.split_once('=') else {
                continue;
            };
            let Some(action) = Action::from_id(id.trim()) else {
                continue;
            };
            let chord = chord.trim();
            let parsed = if chord.is_empty() {
                None
            } else {
                match Chord::parse(chord) {
                    Some(chord) => Some(chord),
                    None => {
                        warn!("Ignoring invalid AntiDupl hotkey \"{chord}\" for {id}");
                        map.map.get(&action).cloned().flatten()
                    }
                }
            };
            map.map.insert(action, parsed);
        }
        map.drop_conflicts();
        map
    }

    fn drop_conflicts(&mut self) {
        let mut seen: Vec<Chord> = Vec::new();
        for action in ACTIONS {
            let Some(chord) = self.map.get(&action).cloned().flatten() else {
                continue;
            };
            if is_reserved(&chord) || seen.contains(&chord) {
                warn!("Dropping conflicting AntiDupl hotkey {} for {}", chord.format(), action.id());
                self.map.insert(action, None);
            } else {
                seen.push(chord);
            }
        }
    }

    pub(crate) fn to_settings(&self) -> String {
        ACTIONS
            .into_iter()
            .map(|action| {
                let chord = self.map.get(&action).cloned().flatten().map_or_else(String::new, |chord| chord.format());
                format!("{}={chord}", action.id())
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    pub(crate) fn chord(&self, action: Action) -> Option<Chord> {
        self.map.get(&action).cloned().flatten()
    }

    pub(crate) fn assign(&mut self, action: Action, chord: Chord) -> Result<(), CaptureError> {
        if is_reserved(&chord) {
            return Err(CaptureError::Reserved);
        }
        if let Some((used_by, _)) = self.map.iter().find(|(other, existing)| **other != action && existing.as_ref() == Some(&chord)) {
            return Err(CaptureError::Used(*used_by));
        }
        self.map.insert(action, Some(chord));
        Ok(())
    }

    fn clear(&mut self, action: Action) {
        self.map.insert(action, None);
    }

    pub(crate) fn action_for(&self, chord: &Chord) -> Option<Action> {
        ACTIONS
            .into_iter()
            .find(|action| self.map.get(action).cloned().flatten().is_some_and(|configured| configured.matches(chord)))
    }
}

pub(crate) fn reset_from_settings(app: &MainWindow) {
    let configured = HotkeyMap::from_settings(app.global::<Settings>().get_similar_images_antidupl_hotkeys().as_str());
    *map().lock().expect("AntiDupl hotkey lock poisoned") = configured;
    refresh(app);
}

static HOTKEYS: OnceLock<Mutex<HotkeyMap>> = OnceLock::new();

fn map() -> &'static Mutex<HotkeyMap> {
    HOTKEYS.get_or_init(|| Mutex::new(HotkeyMap::default()))
}

pub(crate) fn connect(app: &MainWindow) {
    let settings = app.global::<Settings>();
    let configured = HotkeyMap::from_settings(settings.get_similar_images_antidupl_hotkeys().as_str());
    *map().lock().expect("AntiDupl hotkey lock poisoned") = configured;
    refresh(app);

    let a = app.as_weak();
    app.global::<AntiDuplCallabler>().on_action_key(move |text, ctrl, shift, alt| {
        let Some(app) = a.upgrade() else {
            return false;
        };
        let state = app.global::<AntiDuplState>();
        if state.get_processing() || state.get_pair_loading() || app.global::<GuiState>().get_compare_loading() {
            return false;
        }
        let Ok(chord) = chord_from_event(text.as_str(), ctrl, shift, alt) else {
            return false;
        };
        let action = map().lock().expect("AntiDupl hotkey lock poisoned").action_for(&chord);
        let Some(action) = action else {
            return false;
        };
        action.dispatch(&app);
        true
    });

    let a = app.as_weak();
    app.global::<AntiDuplCallabler>().on_begin_hotkey_capture(move |id| {
        let Some(app) = a.upgrade() else {
            return;
        };
        let Some(action) = Action::from_id(id.as_str()) else {
            return;
        };
        app.global::<AntiDuplState>().set_hotkey_capture(id);
        app.global::<AntiDuplState>().set_hotkey_error("".into());
        refresh(&app);
        clear_row_conflict(&app, action);
    });

    let a = app.as_weak();
    app.global::<AntiDuplCallabler>().on_hotkey_key(move |text, ctrl, shift, alt| {
        let Some(app) = a.upgrade() else {
            return false;
        };
        let state = app.global::<AntiDuplState>();
        if state.get_hotkey_capture().is_empty() {
            if text == "\u{1b}" {
                state.set_hotkey_visible(false);
            }
            return true;
        }
        let Some(action) = Action::from_id(state.get_hotkey_capture().as_str()) else {
            state.set_hotkey_capture("".into());
            return true;
        };
        if text == "\u{1b}" {
            state.set_hotkey_capture("".into());
            state.set_hotkey_error("".into());
            return true;
        }
        if matches!(text.as_str(), "\u{8}" | "\u{7f}" | "Backspace" | "Delete") {
            let mut map = map().lock().expect("AntiDupl hotkey lock poisoned");
            map.clear(action);
            save(&app, &map);
            drop(map);
            state.set_hotkey_capture("".into());
            state.set_hotkey_error("".into());
            refresh(&app);
            return true;
        }
        match chord_from_event(text.as_str(), ctrl, shift, alt) {
            Ok(chord) => {
                let result = map().lock().expect("AntiDupl hotkey lock poisoned").assign(action, chord);
                match result {
                    Ok(()) => {
                        let map = map().lock().expect("AntiDupl hotkey lock poisoned");
                        save(&app, &map);
                        drop(map);
                        state.set_hotkey_capture("".into());
                        state.set_hotkey_error("".into());
                        refresh(&app);
                    }
                    Err(error) => {
                        let message = error.message();
                        state.set_hotkey_error(message.clone().into());
                        set_row_conflict(&app, action, &message);
                    }
                }
            }
            Err(error) => {
                let message = error.message();
                state.set_hotkey_error(message.clone().into());
                set_row_conflict(&app, action, &message);
            }
        }
        true
    });

    let a = app.as_weak();
    app.global::<AntiDuplCallabler>().on_reset_hotkeys(move || {
        let Some(app) = a.upgrade() else {
            return;
        };
        *map().lock().expect("AntiDupl hotkey lock poisoned") = HotkeyMap::default();
        let map = map().lock().expect("AntiDupl hotkey lock poisoned");
        save(&app, &map);
        drop(map);
        app.global::<AntiDuplState>().set_hotkey_error("".into());
        app.global::<AntiDuplState>().set_hotkey_capture("".into());
        refresh(&app);
    });

    let a = app.as_weak();
    app.global::<AntiDuplCallabler>().on_close_hotkeys(move || {
        let Some(app) = a.upgrade() else {
            return;
        };
        app.global::<AntiDuplState>().set_hotkey_visible(false);
        app.global::<AntiDuplState>().set_hotkey_capture("".into());
        app.global::<AntiDuplState>().set_hotkey_error("".into());
        refresh(&app);
    });
}

fn save(app: &MainWindow, map: &HotkeyMap) {
    app.global::<Settings>().set_similar_images_antidupl_hotkeys(map.to_settings().into());
}

pub(crate) fn refresh(app: &MainWindow) {
    let map = map().lock().expect("AntiDupl hotkey lock poisoned");
    let state = app.global::<AntiDuplState>();
    state.set_chord_delete_left(chord_text(&map, Action::DeleteLeft).into());
    state.set_chord_delete_right(chord_text(&map, Action::DeleteRight).into());
    state.set_chord_delete_both(chord_text(&map, Action::DeleteBoth).into());
    state.set_chord_replace_right(chord_text(&map, Action::ReplaceRight).into());
    state.set_chord_ignore_pair(chord_text(&map, Action::IgnorePair).into());
    state.set_chord_replace_left(chord_text(&map, Action::ReplaceLeft).into());
    let rows: Vec<AntiDuplHotkeyRow> = ACTIONS
        .into_iter()
        .map(|action| AntiDuplHotkeyRow {
            id: action.id().into(),
            label: action.label().into(),
            chord: chord_text(&map, action).into(),
            conflict: "".into(),
        })
        .collect();
    state.set_hotkey_rows(Rc::new(VecModel::from(rows)).into());
}

fn chord_text(map: &HotkeyMap, action: Action) -> String {
    map.chord(action).map_or_else(String::new, |chord| chord.format())
}

fn clear_row_conflict(app: &MainWindow, action: Action) {
    let rows = app.global::<AntiDuplState>().get_hotkey_rows();
    let Some(model) = rows.as_any().downcast_ref::<VecModel<AntiDuplHotkeyRow>>() else {
        return;
    };
    for index in 0..model.row_count() {
        let Some(mut row) = model.row_data(index) else {
            continue;
        };
        if row.id == action.id() && !row.conflict.is_empty() {
            row.conflict = "".into();
            model.set_row_data(index, row);
        }
    }
}

fn set_row_conflict(app: &MainWindow, action: Action, message: &str) {
    let rows = app.global::<AntiDuplState>().get_hotkey_rows();
    let Some(model) = rows.as_any().downcast_ref::<VecModel<AntiDuplHotkeyRow>>() else {
        return;
    };
    for index in 0..model.row_count() {
        let Some(mut row) = model.row_data(index) else {
            continue;
        };
        if row.id == action.id() {
            row.conflict = message.into();
            model.set_row_data(index, row);
        }
    }
}
