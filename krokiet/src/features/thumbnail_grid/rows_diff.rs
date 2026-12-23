use std::collections::{HashMap, HashSet};
use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices};
use slint::{ComponentHandle, Image, Model, VecModel};

use crate::common::StrDataImagesWithQr;
use crate::features::thumbnail_grid::{GridTool, columns, thumbnails, tool_model};
use crate::{ActiveTab, MainWindow, SingleMainListModel, ThumbnailGridState};

/// One row-level change that can be replayed on the result and thumbnail models.
#[derive(Clone)]
pub(crate) enum RowUpdate {
    Remove { index: usize, count: usize },
    Insert { index: usize, rows: Vec<SingleMainListModel> },
    Update { index: usize, row: SingleMainListModel },
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PatchReport {
    pub removed: usize,
    pub inserted: usize,
    pub updated: usize,
}

/// Computes the row updates that turn `old` into `new` without touching a live model.
pub(crate) fn diff_rows(tool: GridTool, old: &[SingleMainListModel], new: &[SingleMainListModel]) -> Vec<RowUpdate> {
    if old.is_empty() {
        return if new.is_empty() {
            Vec::new()
        } else {
            vec![RowUpdate::Insert { index: 0, rows: new.to_vec() }]
        };
    }

    let old_keys = keys(tool, old);
    let new_keys = keys(tool, new);
    let mut updates = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, &old_keys, &new_keys) {
        match op {
            DiffOp::Equal { old_index, new_index, len } => {
                let paired = slice(old, old_index..old_index + len).iter().zip(slice(new, new_index..new_index + len)).enumerate();
                for (offset, (old_row, new_row)) in paired {
                    if !same_content(old_row, new_row) {
                        updates.push(RowUpdate::Update {
                            index: new_index + offset,
                            row: new_row.clone(),
                        });
                    }
                }
            }
            DiffOp::Delete { old_index, old_len, .. } => updates.push(RowUpdate::Remove { index: old_index, count: old_len }),
            DiffOp::Insert { new_index, new_len, .. } => updates.push(RowUpdate::Insert {
                index: new_index,
                rows: slice(new, new_index..new_index + new_len).to_vec(),
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                updates.push(RowUpdate::Remove { index: old_index, count: old_len });
                updates.push(RowUpdate::Insert {
                    index: new_index,
                    rows: slice(new, new_index..new_index + new_len).to_vec(),
                });
            }
        }
    }
    updates
}

/// Replays the updates on a live model pair. The thumbnail model is spliced in lockstep so an
/// image never points at a different row; a desynchronized thumbnail model is reset instead.
pub(crate) fn apply_updates(app: &MainWindow, tool: GridTool, updates: &[RowUpdate]) -> Option<PatchReport> {
    let (active, model) = tool_model(app)?;
    if active != tool {
        return None;
    }
    let model = model.as_any().downcast_ref::<VecModel<SingleMainListModel>>()?;
    let thumbnails_model = app.global::<ThumbnailGridState>().get_thumbnails();
    let images = thumbnails_model.as_any().downcast_ref::<VecModel<Image>>();
    let in_sync = images.is_some_and(|images| images.row_count() == model.row_count());

    thumbnails::begin_model_change();
    let report = patch_rows(model, if in_sync { images } else { None }, updates);
    if !in_sync {
        thumbnails::reset_for_model(app);
    }
    Some(report)
}

/// True when the diff re-inserts a row that already existed, which is how a column sort shows up:
/// the live model is ordered differently from the freshly built rows, so a patch would move every
/// surviving row. Callers replace the model in that case instead of splicing it.
pub(crate) fn has_moved_rows(tool: GridTool, old: &[SingleMainListModel], updates: &[RowUpdate]) -> bool {
    let old_keys: HashSet<String> = old.iter().filter_map(|row| item_key(tool, row)).collect();
    updates.iter().any(|update| match update {
        RowUpdate::Insert { rows, .. } => rows.iter().filter_map(|row| item_key(tool, row)).any(|key| old_keys.contains(&key)),
        RowUpdate::Remove { .. } | RowUpdate::Update { .. } => false,
    })
}

/// Copies the checkbox and the focus of a surviving row onto its refreshed counterpart.
pub(crate) fn carry_row_flags(tool: GridTool, old: &[SingleMainListModel], new: &mut [SingleMainListModel]) {
    let flags: HashMap<String, (bool, bool)> = old.iter().filter_map(|row| item_key(tool, row).map(|key| (key, (row.checked, row.focused_row)))).collect();
    for row in new {
        let Some(key) = item_key(tool, row) else {
            continue;
        };
        if let Some((checked, focused)) = flags.get(&key) {
            row.checked = *checked;
            row.focused_row = *focused;
        }
    }
}

fn patch_rows(model: &VecModel<SingleMainListModel>, images: Option<&VecModel<Image>>, updates: &[RowUpdate]) -> PatchReport {
    let mut report = PatchReport::default();

    let mut removes: Vec<(usize, usize)> = Vec::new();
    let mut inserts: Vec<(usize, &[SingleMainListModel])> = Vec::new();
    let mut replaces: Vec<(usize, &SingleMainListModel)> = Vec::new();
    for update in updates {
        match update {
            RowUpdate::Remove { index, count } => removes.push((*index, *count)),
            RowUpdate::Insert { index, rows } => inserts.push((*index, rows.as_slice())),
            RowUpdate::Update { index, row } => replaces.push((*index, row)),
        }
    }
    removes.sort_unstable_by_key(|(index, _)| std::cmp::Reverse(*index));
    inserts.sort_unstable_by_key(|(index, _)| *index);
    replaces.sort_unstable_by_key(|(index, _)| *index);

    for (index, count) in removes {
        for _ in 0..count {
            if index >= model.row_count() {
                continue;
            }
            model.remove(index);
            report.removed += 1;
            if let Some(images) = images
                && index < images.row_count()
            {
                images.remove(index);
            }
        }
    }

    for (index, rows) in inserts {
        for (offset, row) in rows.iter().enumerate() {
            let target = index + offset;
            if target > model.row_count() {
                continue;
            }
            model.insert(target, row.clone());
            report.inserted += 1;
            if let Some(images) = images
                && target <= images.row_count()
            {
                images.insert(target, Image::default());
            }
        }
    }

    for (index, row) in replaces {
        if index >= model.row_count() {
            continue;
        }
        model.set_row_data(index, row.clone());
        report.updated += 1;
    }

    report
}

fn keys(tool: GridTool, rows: &[SingleMainListModel]) -> Vec<String> {
    let mut ordinals: HashMap<String, usize> = HashMap::new();
    let mut keys = Vec::with_capacity(rows.len());
    for row in rows {
        if row.header_row {
            let base = header_key(tool, row);
            let ordinal = ordinals.entry(base.clone()).or_default();
            keys.push(format!("H|{base}|{ordinal}"));
            *ordinal += 1;
        } else {
            keys.push(item_key(tool, row).unwrap_or_default());
        }
    }
    keys
}

fn header_key(tool: GridTool, row: &SingleMainListModel) -> String {
    match tool {
        GridTool::ImagesWithQr => {
            let path = str_at(row, StrDataImagesWithQr::Path as usize);
            let name = str_at(row, StrDataImagesWithQr::Name as usize);
            let payload = str_at(row, StrDataImagesWithQr::Payload as usize);
            let count = str_at(row, StrDataImagesWithQr::PayloadCount as usize);
            format!("{path}|{name}|{payload}|{count}")
        }
        _ => {
            let columns = columns(tool);
            let path = str_at(row, columns.path);
            let name = str_at(row, columns.name);
            format!("{path}|{name}")
        }
    }
}

fn item_key(tool: GridTool, row: &SingleMainListModel) -> Option<String> {
    row_key(tool.active_tab(), row)
}

/// Stable identity of one result row, shared by the row diff and the viewport anchor.
pub(crate) fn row_key(active_tab: ActiveTab, row: &SingleMainListModel) -> Option<String> {
    if row.header_row {
        return None;
    }
    if active_tab == ActiveTab::ImagesWithQr {
        // The extracted preview survives an archive rewrite, unlike the member index, so it is
        // the stable identity while the temporary files live.
        let preview = str_at(row, StrDataImagesWithQr::PreviewPath as usize);
        if !preview.is_empty() {
            return Some(format!("I|{preview}"));
        }
    }
    let path = str_at(row, active_tab.get_str_path_idx());
    let name = str_at(row, active_tab.get_str_name_idx());
    Some(format!("I|{path}\u{0}{name}"))
}

fn same_content(left: &SingleMainListModel, right: &SingleMainListModel) -> bool {
    left.checked == right.checked
        && left.header_row == right.header_row
        && left.filled_header_row == right.filled_header_row
        && left.focused_row == right.focused_row
        && left.val_str.iter().eq(right.val_str.iter())
        && left.val_int.iter().eq(right.val_int.iter())
}

fn str_at(row: &SingleMainListModel, index: usize) -> String {
    row.val_str.iter().nth(index).map(|value| value.to_string()).unwrap_or_default()
}

// `capture_diff_slices` hands out ranges; a single bad op must not panic the UI thread.
fn slice<T>(items: &[T], range: Range<usize>) -> &[T] {
    items.get(range).unwrap_or_default()
}

/// Number of item rows whose image cannot be located. A refresh that suddenly reports every row is
/// a broken preview extraction, not a broken model update.
pub(crate) fn missing_image_count(tool: GridTool, rows: &[SingleMainListModel]) -> usize {
    rows.iter().filter(|row| !row.header_row && image_path_missing(tool, row)).count()
}

fn image_path_missing(tool: GridTool, row: &SingleMainListModel) -> bool {
    if tool == GridTool::ImagesWithQr {
        return str_at(row, StrDataImagesWithQr::PreviewPath as usize).is_empty();
    }
    let columns = columns(tool);
    str_at(row, columns.path).is_empty() || str_at(row, columns.name).is_empty()
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, SharedString, VecModel};

    use super::*;
    use crate::common::{MAX_INT_DATA_IMAGES_WITH_QR, MAX_INT_DATA_SIMILAR_IMAGES, MAX_STR_DATA_IMAGES_WITH_QR, MAX_STR_DATA_SIMILAR_IMAGES, StrDataSimilarImages};

    fn row(path: &str, name: &str, preview: &str) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
        strings[StrDataImagesWithQr::Path as usize] = path.into();
        strings[StrDataImagesWithQr::Name as usize] = name.into();
        strings[StrDataImagesWithQr::PreviewPath as usize] = preview.into();
        SingleMainListModel {
            val_str: ModelRc::new(VecModel::from(strings)),
            val_int: ModelRc::new(VecModel::from(vec![0; MAX_INT_DATA_IMAGES_WITH_QR])),
            ..Default::default()
        }
    }

    fn header(payload: &str) -> SingleMainListModel {
        let mut row = row("", "", "");
        row.header_row = true;
        row.filled_header_row = false;
        let mut strings: Vec<SharedString> = row.val_str.iter().collect();
        if let Some(slot) = strings.get_mut(StrDataImagesWithQr::Payload as usize) {
            *slot = payload.into();
        }
        if let Some(slot) = strings.get_mut(StrDataImagesWithQr::PayloadCount as usize) {
            *slot = "1".into();
        }
        row.val_str = ModelRc::new(VecModel::from(strings));
        row
    }

    fn qr_group(archive: &str, payload: &str, pages: &[(&str, &str)]) -> Vec<SingleMainListModel> {
        let mut rows = vec![header(payload)];
        rows.extend(pages.iter().map(|(name, preview)| row(archive, name, preview)));
        rows
    }

    fn model(rows: &[SingleMainListModel]) -> VecModel<SingleMainListModel> {
        VecModel::from(rows.to_vec())
    }

    fn to_rows(model: &VecModel<SingleMainListModel>) -> Vec<SingleMainListModel> {
        model.iter().collect()
    }

    #[test]
    fn removing_one_page_of_a_group_is_a_single_remove() {
        let old = [
            qr_group("a.cbz", "p", &[("1.jpg", "/p/1"), ("2.jpg", "/p/2")]),
            qr_group("a.cbz", "q", &[("3.jpg", "/p/3")]),
        ]
        .concat();
        let new = [qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]), qr_group("a.cbz", "q", &[("3.jpg", "/p/3")])].concat();

        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);

        assert_eq!(updates.len(), 1, "only the removed page may change");
        assert!(matches!(updates.first(), Some(RowUpdate::Remove { index: 2, count: 1 })));
    }

    #[test]
    fn a_group_that_loses_every_page_takes_its_header_with_it() {
        let old = [qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]), qr_group("a.cbz", "q", &[("3.jpg", "/p/3")])].concat();
        let new = qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]);

        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);
        let patched = model(&old);
        patch_rows(&patched, None, &updates);

        assert_rows_eq(&to_rows(&patched), &new);
        assert_eq!(updates.iter().filter(|update| matches!(update, RowUpdate::Remove { .. })).count(), 1);
    }

    #[test]
    fn a_new_group_is_inserted_at_its_position() {
        let old = qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]);
        let new = [qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]), qr_group("b.cbz", "q", &[("2.jpg", "/q/2")])].concat();

        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);
        let patched = model(&old);
        patch_rows(&patched, None, &updates);

        assert_rows_eq(&to_rows(&patched), &new);
        assert!(matches!(updates.first(), Some(RowUpdate::Insert { index: 2, .. })));
    }

    #[test]
    fn path_group_headers_from_different_directories_stay_distinct() {
        let header_at = |path: &str, name: &str| {
            let mut row = header("payload");
            let mut strings: Vec<SharedString> = row.val_str.iter().collect();
            strings[StrDataImagesWithQr::Path as usize] = path.into();
            strings[StrDataImagesWithQr::Name as usize] = name.into();
            row.val_str = ModelRc::new(VecModel::from(strings));
            row
        };
        let rows = vec![header_at("/one", "one"), header_at("/two", "two")];
        let keys = keys(GridTool::ImagesWithQr, &rows);
        assert_ne!(keys[0], keys[1]);
        assert!(diff_rows(GridTool::ImagesWithQr, &rows, &rows).is_empty());
    }

    #[test]
    fn two_groups_with_the_same_payload_keep_their_own_headers() {
        let rows = [qr_group("a.cbz", "same", &[("1.jpg", "/p/1")]), qr_group("a.cbz", "same", &[("2.jpg", "/p/2")])].concat();

        let updates = diff_rows(GridTool::ImagesWithQr, &rows, &rows);

        assert!(updates.is_empty(), "an unchanged result must produce no row events");
    }

    fn header_with_archive(rows: &mut [SingleMainListModel], archive: &str) {
        let mut strings: Vec<SharedString> = rows[0].val_str.iter().collect();
        strings[StrDataImagesWithQr::Path as usize] = archive.into();
        strings[StrDataImagesWithQr::Name as usize] = archive.into();
        rows[0].val_str = ModelRc::new(VecModel::from(strings));
    }

    #[test]
    fn headers_from_different_archives_with_the_same_payload_stay_distinct() {
        let mut first = qr_group("a.cbz", "same", &[("1.jpg", "/p/1")]);
        let mut second = qr_group("b.cbz", "same", &[("1.jpg", "/p/2")]);
        header_with_archive(&mut first, "a.cbz");
        header_with_archive(&mut second, "b.cbz");

        let rows = [first.clone(), second.clone()].concat();
        let row_keys = keys(GridTool::ImagesWithQr, &rows);
        assert_ne!(row_keys[0], row_keys[2], "archive headers must not share a key");

        let old = [first.clone(), second.clone()].concat();
        let new = [second, first].concat();
        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);
        let patched = model(&old);
        patch_rows(&patched, None, &updates);
        assert_rows_eq(&to_rows(&patched), &new);
    }

    #[test]
    fn a_converted_archive_keeps_its_rows_because_the_preview_is_stable() {
        let page = ("1.jpg", "/p/1");
        let old = qr_group("a.cbr", "p", &[page]);
        let new = qr_group("a.cbz", "p", &[page]);

        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);

        assert_eq!(updates.len(), 1, "the page keeps its preview based identity");
        assert!(matches!(updates.first(), Some(RowUpdate::Update { index: 1, .. })));
    }

    #[test]
    fn a_changed_preview_path_replaces_the_row_and_its_image() {
        let old = qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]);
        let new = qr_group("a.cbz", "p", &[("1.jpg", "/p/1b")]);

        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);

        let patched = model(&old);
        let images = VecModel::from(vec![Image::default(); old.len()]);
        patch_rows(&patched, Some(&images), &updates);

        assert_rows_eq(&to_rows(&patched), &new);
        assert!(
            updates.iter().any(|update| matches!(update, RowUpdate::Insert { .. })),
            "a new preview file must not reuse the old image"
        );
    }

    #[test]
    fn the_thumbnail_model_is_spliced_in_lockstep() {
        let old = [
            qr_group("a.cbz", "p", &[("1.jpg", "/p/1"), ("2.jpg", "/p/2")]),
            qr_group("a.cbz", "q", &[("3.jpg", "/p/3")]),
        ]
        .concat();
        let new = [qr_group("a.cbz", "p", &[("2.jpg", "/p/2")]), qr_group("a.cbz", "q", &[("3.jpg", "/p/3")])].concat();
        let updates = diff_rows(GridTool::ImagesWithQr, &old, &new);

        let rows = model(&old);
        let images = VecModel::from((0..old.len()).map(|_| Image::default()).collect::<Vec<_>>());
        let report = patch_rows(&rows, Some(&images), &updates);

        assert_eq!(rows.row_count(), new.len());
        assert_eq!(images.row_count(), rows.row_count());
        assert_eq!(report.removed, 1);
        assert_rows_eq(&to_rows(&rows), &new);
    }

    #[test]
    fn a_row_without_a_preview_is_counted_as_missing() {
        let mut rows = qr_group("a.cbz", "p", &[("1.jpg", "/p/1")]);
        rows.push(row("a.cbz", "2.jpg", ""));

        assert_eq!(missing_image_count(GridTool::ImagesWithQr, &rows), 1);
    }

    fn antidupl_header() -> SingleMainListModel {
        SingleMainListModel {
            header_row: true,
            filled_header_row: false,
            ..Default::default()
        }
    }

    fn antidupl_row(dir: &str, name: &str) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); MAX_STR_DATA_SIMILAR_IMAGES];
        strings[StrDataSimilarImages::Path as usize] = dir.into();
        strings[StrDataSimilarImages::Name as usize] = name.into();
        SingleMainListModel {
            val_str: ModelRc::new(VecModel::from(strings)),
            val_int: ModelRc::new(VecModel::from(vec![0; MAX_INT_DATA_SIMILAR_IMAGES])),
            ..Default::default()
        }
    }

    fn antidupl_group(dir: &str, names: &[&str]) -> Vec<SingleMainListModel> {
        let mut rows = vec![antidupl_header()];
        rows.extend(names.iter().map(|name| antidupl_row(dir, name)));
        rows
    }

    #[test]
    fn an_antidupl_delete_removes_only_the_deleted_row() {
        let old = [antidupl_group("a", &["1.jpg", "2.jpg", "3.jpg"]), antidupl_group("b", &["4.jpg", "5.jpg"])].concat();
        let new = [antidupl_group("a", &["1.jpg", "3.jpg"]), antidupl_group("b", &["4.jpg", "5.jpg"])].concat();

        let updates = diff_rows(GridTool::SimilarImagesAntiDupl, &old, &new);
        let patched = model(&old);
        patch_rows(&patched, None, &updates);

        assert_rows_eq(&to_rows(&patched), &new);
        assert_eq!(updates.len(), 1, "only the deleted file may change");
        assert!(matches!(updates.first(), Some(RowUpdate::Remove { index: 2, count: 1 })));
        assert!(!has_moved_rows(GridTool::SimilarImagesAntiDupl, &old, &updates));
    }

    #[test]
    fn a_vanished_antidupl_group_keeps_the_later_groups_aligned() {
        let old = [antidupl_group("a", &["1.jpg", "2.jpg"]), antidupl_group("b", &["3.jpg", "4.jpg"])].concat();
        let new = antidupl_group("b", &["3.jpg", "4.jpg"]);

        let updates = diff_rows(GridTool::SimilarImagesAntiDupl, &old, &new);
        let patched = model(&old);
        patch_rows(&patched, None, &updates);

        assert_rows_eq(&to_rows(&patched), &new);
        assert!(!has_moved_rows(GridTool::SimilarImagesAntiDupl, &old, &updates));
    }

    #[test]
    fn an_antidupl_rename_replaces_the_row_and_its_image() {
        let old = antidupl_group("a", &["1.jpg", "2.jpg"]);
        let new = antidupl_group("a", &["1_2.jpg", "2.jpg"]);

        let updates = diff_rows(GridTool::SimilarImagesAntiDupl, &old, &new);
        let patched = model(&old);
        let images = VecModel::from((0..old.len()).map(|_| Image::default()).collect::<Vec<_>>());
        patch_rows(&patched, Some(&images), &updates);

        assert_rows_eq(&to_rows(&patched), &new);
        assert_eq!(images.row_count(), patched.row_count());
        assert!(
            updates.iter().any(|update| matches!(update, RowUpdate::Insert { .. })),
            "a renamed file must not reuse the old row image"
        );
        assert!(!has_moved_rows(GridTool::SimilarImagesAntiDupl, &old, &updates));
    }

    #[test]
    fn a_reordered_antidupl_result_is_reported_as_moved() {
        let old = [antidupl_group("a", &["1.jpg", "2.jpg"])].concat();
        let mut new = old.clone();
        new.swap(1, 2);

        let updates = diff_rows(GridTool::SimilarImagesAntiDupl, &old, &new);

        assert!(has_moved_rows(GridTool::SimilarImagesAntiDupl, &old, &updates));
    }

    #[test]
    fn a_surviving_antidupl_row_keeps_its_checkbox_and_focus() {
        let mut old = antidupl_group("a", &["1.jpg", "2.jpg"]);
        old[1].checked = true;
        old[1].focused_row = true;
        let mut new = antidupl_group("a", &["1.jpg", "2.jpg"]);

        carry_row_flags(GridTool::SimilarImagesAntiDupl, &old, &mut new);

        assert!(new[1].checked);
        assert!(new[1].focused_row);
        assert!(!new[2].checked);
        assert!(!new[2].focused_row);
    }

    fn assert_rows_eq(actual: &[SingleMainListModel], expected: &[SingleMainListModel]) {
        assert_eq!(actual.len(), expected.len(), "row count");
        for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
            assert!(same_content(actual, expected), "row {index} differs");
        }
    }
}
