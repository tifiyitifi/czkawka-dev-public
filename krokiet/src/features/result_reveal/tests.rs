// fork: result-reveal

use std::path::{Path, PathBuf};

use slint::{ModelRc, SharedString, VecModel};

use super::*;
use crate::common::{MAX_STR_DATA_IMAGES_WITH_QR, StrDataImagesWithQr, StrDataSimilarImages};
use crate::{ActiveTab, SingleMainListModel};

fn row(active_tab: ActiveTab, path: &str, name: &str, header: bool) -> SingleMainListModel {
    let mut values = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
    let (path_index, name_index) = match active_tab {
        ActiveTab::ImagesWithQr => (StrDataImagesWithQr::Path as usize, StrDataImagesWithQr::Name as usize),
        _ => (StrDataSimilarImages::Path as usize, StrDataSimilarImages::Name as usize),
    };
    values[path_index] = path.into();
    values[name_index] = name.into();
    SingleMainListModel {
        checked: false,
        header_row: header,
        filled_header_row: header,
        focused_row: false,
        val_str: ModelRc::new(VecModel::from(values)),
        val_int: ModelRc::new(VecModel::from(Vec::<i32>::new())),
    }
}

fn model(rows: Vec<SingleMainListModel>) -> ModelRc<SingleMainListModel> {
    ModelRc::new(VecModel::from(rows))
}

#[test]
fn a_qr_archive_member_reveals_the_archive() {
    let rows = model(vec![row(ActiveTab::ImagesWithQr, "C:/work/books/book.cbz", "pages/001.png", false)]);
    assert_eq!(reveal_target(&rows, ActiveTab::ImagesWithQr, true, 0), Some(PathBuf::from("C:/work/books/book.cbz")));
}

#[test]
fn a_qr_loose_image_reveals_the_image() {
    let rows = model(vec![row(ActiveTab::ImagesWithQr, "C:/work/inbox", "a.png", false)]);
    assert_eq!(reveal_target(&rows, ActiveTab::ImagesWithQr, false, 0), Some(PathBuf::from("C:/work/inbox").join("a.png")));
}

#[test]
fn an_antidupl_row_reveals_the_image() {
    let rows = model(vec![row(ActiveTab::SimilarImagesAntiDupl, "C:/work/inbox", "b.jpg", false)]);
    assert_eq!(
        reveal_target(&rows, ActiveTab::SimilarImagesAntiDupl, false, 0),
        Some(PathBuf::from("C:/work/inbox").join("b.jpg"))
    );
}

#[test]
fn a_header_row_reveals_nothing() {
    let rows = model(vec![row(ActiveTab::SimilarImagesAntiDupl, "C:/work/inbox", "", true)]);
    assert_eq!(reveal_target(&rows, ActiveTab::SimilarImagesAntiDupl, false, 0), None);
}

#[test]
fn another_tool_row_reveals_nothing() {
    let rows = model(vec![row(ActiveTab::DuplicateFiles, "C:/work/inbox", "a.jpg", false)]);
    assert_eq!(reveal_target(&rows, ActiveTab::DuplicateFiles, false, 0), None);
}

#[test]
fn a_present_target_is_revealed() {
    let target = Path::new("C:/work/inbox/a.jpg");
    assert_eq!(decide_reveal(target, true, false), RevealDecision::Reveal(target.to_path_buf()));
}

#[test]
fn a_missing_target_falls_back_to_its_parent() {
    let target = Path::new("C:/work/inbox/a.jpg");
    assert_eq!(decide_reveal(target, false, true), RevealDecision::OpenParent(PathBuf::from("C:/work/inbox")));
}

#[test]
fn a_missing_target_without_a_parent_is_skipped() {
    assert_eq!(decide_reveal(Path::new("a.jpg"), false, false), RevealDecision::Skip);
}

#[test]
fn windows_select_argument_quotes_the_native_path() {
    assert_eq!(windows_select_argument(Path::new("C:/work/inbox/a.jpg")), r#"/select,"C:\work\inbox\a.jpg""#);
}
