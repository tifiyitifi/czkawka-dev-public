use std::fmt::Debug;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use czkawka_core::common::config_cache_path::get_config_cache_path;
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::re_exported::{FilterType, HashAlg};
use czkawka_core::tools::duplicate::{DuplicateFinder, DuplicateFinderParameters, SavedResults as DuplicateSavedResults};
use czkawka_core::tools::images_with_qr::{ImagesWithQr, SavedResults as QrSavedResults};
use czkawka_core::tools::similar_images::{GeometricInvariance, SimilarImagesParameters};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::connect_scan::set_common_settings;
use crate::settings::combo_box::{StringComboBoxItem, StringComboBoxItems};
use crate::settings::model::SettingsCustom;
use crate::shared_models::SharedModels;
use crate::{ActiveTab, Callabler, GuiState, MainWindow, SingleMainListModel};

const SCHEMA: u32 = 1;
const SESSION_FILE: &str = "last_session.json";
const SESSION_SUBFOLDER: &str = "session";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SnapshotRow {
    checked: bool,
    header_row: bool,
    filled_header_row: bool,
    focused_row: bool,
    val_str: Vec<String>,
    val_int: Vec<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionGui {
    images_with_qr_archive_mode: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum SessionTool {
    ImagesWithQr(QrSavedResults),
    Duplicate(DuplicateSavedResults),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionFile {
    schema: u32,
    app_version: String,
    saved_at_ms: u64,
    tool: SessionTool,
    settings: SettingsCustom,
    rows: Vec<SnapshotRow>,
    gui: SessionGui,
}

pub(crate) fn save(app: &MainWindow, active_tab: ActiveTab, settings: &SettingsCustom, shared_models: &Arc<Mutex<SharedModels>>) {
    let Some(tool) = snapshot_tool(active_tab, shared_models) else {
        return;
    };
    let rows = active_tab
        .get_tool_model(app)
        .iter()
        .map(|row| SnapshotRow {
            checked: row.checked,
            header_row: row.header_row,
            filled_header_row: row.filled_header_row,
            focused_row: row.focused_row,
            val_str: row.val_str.iter().map(|value| value.to_string()).collect(),
            val_int: row.val_int.iter().collect(),
        })
        .collect();
    let session = SessionFile {
        schema: SCHEMA,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        saved_at_ms: now_ms(),
        tool,
        settings: settings.clone(),
        rows,
        gui: SessionGui {
            images_with_qr_archive_mode: app.global::<GuiState>().get_images_with_qr_archive_mode(),
        },
    };
    if let Err(error) = write_session(&session) {
        log::warn!("Cannot save the last scan session: {error}");
    }
}

pub(crate) fn restore_on_startup(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>, stop_flag: &Arc<AtomicBool>) {
    let Some(session) = read_session() else {
        return;
    };
    if session.schema != SCHEMA {
        log::warn!("Ignoring the last scan session with schema {}", session.schema);
        return;
    }
    if session.rows.is_empty() {
        return;
    }
    let SessionFile { tool, settings, rows, gui, .. } = session;
    let (active_tab, model) = match &tool {
        SessionTool::ImagesWithQr(saved) => {
            let Some((active_tab, rows)) = restore_qr(&settings, saved, shared_models, stop_flag) else {
                return;
            };
            (active_tab, crate::connect_scan::rows_into_model(rows))
        }
        SessionTool::Duplicate(saved) => (restore_duplicate(&settings, saved, shared_models, stop_flag), snapshot_rows_into_model(rows)),
    };

    active_tab.set_tool_model(app, model);
    log::info!("Restored the last scan session with {} rows", active_tab.get_tool_model(app).row_count());
    app.global::<GuiState>().set_active_tab(active_tab);
    if active_tab == ActiveTab::ImagesWithQr {
        app.global::<GuiState>().set_images_with_qr_archive_mode(gui.images_with_qr_archive_mode);
    }
    app.global::<Callabler>().invoke_tab_changed();
}

fn restore_qr(
    settings: &SettingsCustom,
    saved: &QrSavedResults,
    shared_models: &Arc<Mutex<SharedModels>>,
    stop_flag: &Arc<AtomicBool>,
) -> Option<(ActiveTab, Vec<crate::connect_scan::PlainRow>)> {
    let params = similar_images_params(settings)?;
    let mut tool = ImagesWithQr::from_saved_results(params, saved.clone());
    set_common_settings(&mut tool, settings, stop_flag);
    crate::features::images_with_qr::extract_archive_previews(&mut tool, None, stop_flag.as_ref());
    let rows = crate::features::images_with_qr::rows_for_tool(&tool);
    shared_models.lock().expect("Shared models poisoned").shared_images_with_qr_state = Some(tool);
    Some((ActiveTab::ImagesWithQr, rows))
}

fn restore_duplicate(settings: &SettingsCustom, saved: &DuplicateSavedResults, shared_models: &Arc<Mutex<SharedModels>>, stop_flag: &Arc<AtomicBool>) -> ActiveTab {
    let params = duplicate_params(settings);
    let mut tool = DuplicateFinder::from_saved_results(params, saved.clone());
    set_common_settings(&mut tool, settings, stop_flag);
    shared_models.lock().expect("Shared models poisoned").shared_duplication_state = Some(tool);
    ActiveTab::DuplicateFiles
}

fn snapshot_tool(active_tab: ActiveTab, shared_models: &Arc<Mutex<SharedModels>>) -> Option<SessionTool> {
    let shared = shared_models.lock().expect("Shared models poisoned");
    match active_tab {
        ActiveTab::ImagesWithQr => shared.shared_images_with_qr_state.as_ref().map(|tool| SessionTool::ImagesWithQr(tool.saved_results())),
        ActiveTab::DuplicateFiles => shared.shared_duplication_state.as_ref().map(|tool| SessionTool::Duplicate(tool.saved_results())),
        _ => None,
    }
}

fn snapshot_rows_into_model(rows: Vec<SnapshotRow>) -> ModelRc<SingleMainListModel> {
    let rows: Vec<SingleMainListModel> = rows
        .into_iter()
        .map(|row| SingleMainListModel {
            checked: false,
            header_row: row.header_row,
            filled_header_row: row.filled_header_row,
            focused_row: false,
            val_str: ModelRc::new(VecModel::from(row.val_str.into_iter().map(SharedString::from).collect::<Vec<_>>())),
            val_int: ModelRc::new(VecModel::from(row.val_int)),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

fn similar_images_params(settings: &SettingsCustom) -> Option<SimilarImagesParameters> {
    let items = StringComboBoxItems::regenerate_items();
    let hash_size = settings.similar_images_sub_hash_size.parse::<u8>().ok()?;
    let hash_alg = combo_value(&items.image_hash_alg, &settings.similar_images_sub_hash_alg).unwrap_or(HashAlg::Mean);
    let filter = combo_value(&items.resize_algorithm, &settings.similar_images_sub_resize_algorithm).unwrap_or(FilterType::Lanczos3);
    let geometric = combo_value(&items.image_geometric_invariance, &settings.similar_images_sub_geometric_invariance).unwrap_or(GeometricInvariance::Off);
    Some(SimilarImagesParameters::new(
        settings.similar_images_sub_similarity as u32,
        hash_size,
        hash_alg,
        filter,
        false,
        false,
        geometric,
    ))
}

fn duplicate_params(settings: &SettingsCustom) -> DuplicateFinderParameters {
    let items = StringComboBoxItems::regenerate_items();
    let check_method = combo_value(&items.duplicates_check_method, &settings.duplicates_sub_check_method).unwrap_or(CheckingMethod::Hash);
    let hash_type = combo_value(&items.duplicates_hash_type, &settings.duplicates_sub_available_hash_type).unwrap_or(HashType::Blake3);
    DuplicateFinderParameters::new(
        check_method,
        hash_type,
        settings.duplicate_use_prehash,
        settings.duplicate_minimal_hash_cache_size as u64,
        settings.duplicate_minimal_prehash_cache_size as u64,
        settings.duplicates_sub_name_case_sensitive,
    )
}

fn combo_value<T: Clone + Debug>(items: &[StringComboBoxItem<T>], config_name: &str) -> Option<T> {
    items.iter().find(|item| item.config_name == config_name).map(|item| item.value.clone())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_millis() as u64)
}

fn write_session(session: &SessionFile) -> Result<(), String> {
    let dir = session_dir().ok_or_else(|| "no writable session directory".to_string())?;
    let path = dir.join(SESSION_FILE);
    let bytes = serde_json::to_vec(session).map_err(|error| format!("cannot serialize the session: {error}"))?;
    let tmp = dir.join(format!("{SESSION_FILE}.tmp"));
    std::fs::write(&tmp, bytes).map_err(|error| format!("cannot write {}: {error}", tmp.to_string_lossy()))?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    std::fs::rename(&tmp, &path).map_err(|error| format!("cannot replace {}: {error}", path.to_string_lossy()))
}

fn read_session() -> Option<SessionFile> {
    let dir = session_dir()?;
    let path = dir.join(SESSION_FILE);
    let bytes = std::fs::read(&path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(session) => Some(session),
        Err(error) => {
            log::warn!("Cannot read the last scan session {}: {error}", path.to_string_lossy());
            None
        }
    }
}

fn session_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = executable_session_dir() {
            return Some(dir);
        }
        let dir = get_config_cache_path().map(|path| path.config_folder.join(SESSION_SUBFOLDER));
        if let Some(dir) = dir
            && std::fs::create_dir_all(&dir).is_ok()
        {
            return Some(dir);
        }
        None
    })
    .clone()
}

fn executable_session_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join(SESSION_SUBFOLDER);
    std::fs::create_dir_all(&dir).ok()?;
    let probe = dir.join(".write_probe");
    std::fs::write(&probe, b"").ok()?;
    let _ = std::fs::remove_file(&probe);
    Some(dir)
}

#[cfg(test)]
mod tests {
    use czkawka_core::tools::images_with_qr::{Info, SavedResults};
    use slint::Model;

    use super::{SCHEMA, SessionFile, SessionGui, SessionTool, SnapshotRow, snapshot_rows_into_model};

    #[test]
    fn the_session_file_survives_a_json_roundtrip() {
        let session = SessionFile {
            schema: SCHEMA,
            app_version: "test".to_string(),
            saved_at_ms: 1,
            tool: SessionTool::ImagesWithQr(SavedResults {
                groups: Vec::new(),
                information: Info::default(),
                scan_archives: true,
                grouping: Default::default(),
            }),
            settings: crate::settings::model::SettingsCustom::default(),
            rows: vec![SnapshotRow {
                checked: false,
                header_row: false,
                filled_header_row: false,
                focused_row: false,
                val_str: vec!["value".to_string()],
                val_int: vec![7],
            }],
            gui: SessionGui {
                images_with_qr_archive_mode: true,
            },
        };
        let json = serde_json::to_string(&session).unwrap();
        let decoded: SessionFile = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.schema, SCHEMA);
        assert_eq!(decoded.rows.len(), 1);
        assert!(decoded.gui.images_with_qr_archive_mode);
    }

    #[test]
    fn restored_rows_keep_the_content_and_clear_the_selection() {
        let rows = snapshot_rows_into_model(vec![SnapshotRow {
            checked: true,
            header_row: false,
            filled_header_row: false,
            focused_row: true,
            val_str: vec!["name".to_string()],
            val_int: vec![42],
        }]);
        let row = rows.row_data(0).unwrap();
        assert!(!row.checked);
        assert!(!row.focused_row);
        assert_eq!(row.val_str.iter().map(|value| value.to_string()).collect::<Vec<_>>(), ["name"]);
        assert_eq!(row.val_int.iter().collect::<Vec<_>>(), [42]);
    }
}
