// fork: result-reveal

use std::path::{Path, PathBuf};

use slint::Model;

use crate::common::{StrDataImagesWithQr, StrDataSimilarImages};
use crate::{ActiveTab, SingleMainListModel};

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RevealDecision {
    Reveal(PathBuf),
    OpenParent(PathBuf),
    Skip,
}

/// The file a result row should select in the file manager.
pub(crate) fn reveal_target(model: &impl Model<Data = SingleMainListModel>, active_tab: ActiveTab, archive_mode: bool, index: usize) -> Option<PathBuf> {
    let (path_index, name_index, archive_only) = match active_tab {
        // fork: images-with-qr - a member's path column is its archive.
        ActiveTab::ImagesWithQr => (StrDataImagesWithQr::Path as usize, StrDataImagesWithQr::Name as usize, archive_mode),
        // fork: similar-images-antidupl
        ActiveTab::SimilarImagesAntiDupl => (StrDataSimilarImages::Path as usize, StrDataSimilarImages::Name as usize, false),
        _ => return None,
    };
    let row = model.row_data(index)?;
    if row.header_row {
        return None;
    }
    let path = string_at(&row.val_str, path_index)?;
    if archive_only {
        return Some(PathBuf::from(path));
    }
    let name = string_at(&row.val_str, name_index)?;
    Some(PathBuf::from(path).join(name))
}

fn string_at(values: &impl Model<Data = slint::SharedString>, index: usize) -> Option<String> {
    values.row_data(index).filter(|value| !value.is_empty()).map(|value| value.to_string())
}

/// A gone file cannot be selected, so the row falls back to its folder.
pub(crate) fn decide_reveal(target: &Path, target_exists: bool, parent_exists: bool) -> RevealDecision {
    if target_exists {
        return RevealDecision::Reveal(target.to_path_buf());
    }
    match target.parent() {
        Some(parent) if parent_exists => RevealDecision::OpenParent(parent.to_path_buf()),
        _ => RevealDecision::Skip,
    }
}

pub(crate) fn reveal_in_file_manager(target: &Path) {
    let parent_exists = target.parent().is_some_and(Path::exists);
    match decide_reveal(target, target.exists(), parent_exists) {
        RevealDecision::Reveal(path) => reveal_path(&path),
        RevealDecision::OpenParent(dir) => open_folder(&dir),
        RevealDecision::Skip => log::warn!("Cannot reveal \"{}\": the file and its folder are gone", target.display()),
    }
}

#[cfg(windows)]
fn reveal_path(path: &Path) {
    use std::os::windows::process::CommandExt;

    let argument = windows_select_argument(path);
    if let Err(error) = std::process::Command::new("explorer.exe").raw_arg(argument).spawn() {
        log::error!("Failed to reveal \"{}\" in the file manager: {error}", path.display());
    }
}

#[cfg(not(windows))]
fn reveal_path(path: &Path) {
    match path.parent() {
        Some(parent) => open_folder(parent),
        None => log::warn!("Cannot reveal \"{}\": it has no parent folder", path.display()),
    }
}

fn open_folder(dir: &Path) {
    if let Err(error) = open::that_detached(dir) {
        log::error!("Failed to open \"{}\" in the file manager: {error}", dir.display());
    }
}

/// Explorer's `/select,` argument; the item must be quoted for paths with spaces.
pub(crate) fn windows_select_argument(path: &Path) -> String {
    let native = path.to_string_lossy().replace('/', "\\");
    format!("/select,\"{native}\"")
}
