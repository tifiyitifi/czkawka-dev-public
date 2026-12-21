use std::cmp::Ordering;
use std::mem;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::common::{IntDataImagesWithQr, StrDataImagesWithQr, connect_i32_into_u64};
use crate::connect_row_selection::recalculate_small_selection_if_needed;
use crate::{ActiveTab, Callabler, GuiState, MainWindow, SingleMainListModel, SortColumnMode, flk};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GroupSortKey {
    ArchivePath,
    QrContent,
    PageCount,
    TotalSize,
    Similarity,
    ModificationDate,
    QrCount,
    Dimensions,
    Checked,
}

const ALL_KEYS: [GroupSortKey; 9] = [
    GroupSortKey::ArchivePath,
    GroupSortKey::QrContent,
    GroupSortKey::PageCount,
    GroupSortKey::TotalSize,
    GroupSortKey::Similarity,
    GroupSortKey::ModificationDate,
    GroupSortKey::QrCount,
    GroupSortKey::Dimensions,
    GroupSortKey::Checked,
];

impl GroupSortKey {
    fn index(self) -> i32 {
        ALL_KEYS.iter().position(|key| *key == self).map_or(0, |index| index as i32)
    }

    fn from_index(index: i32) -> Self {
        usize::try_from(index).ok().and_then(|index| ALL_KEYS.get(index).copied()).unwrap_or(Self::ArchivePath)
    }

    fn for_column(column_idx: i32) -> Option<Self> {
        match column_idx {
            0 => Some(Self::Checked),
            1 => Some(Self::Similarity),
            2 => Some(Self::QrContent),
            3 => Some(Self::QrCount),
            4 => Some(Self::TotalSize),
            5 => Some(Self::Dimensions),
            6 | 7 => Some(Self::ArchivePath),
            8 => Some(Self::ModificationDate),
            _ => None,
        }
    }

    fn column_index(self) -> Option<i32> {
        match self {
            Self::ArchivePath => Some(7),
            Self::QrContent => Some(2),
            Self::PageCount => None,
            Self::TotalSize => Some(4),
            Self::Similarity => Some(1),
            Self::ModificationDate => Some(8),
            Self::QrCount => Some(3),
            Self::Dimensions => Some(5),
            Self::Checked => Some(0),
        }
    }
}

pub(crate) fn group_sort_names() -> Vec<SharedString> {
    ALL_KEYS
        .iter()
        .map(|key| {
            let label = match key {
                GroupSortKey::ArchivePath => flk!("images_with_qr_sort_by_archive"),
                GroupSortKey::QrContent => flk!("images_with_qr_sort_by_qr_content"),
                GroupSortKey::PageCount => flk!("images_with_qr_sort_by_page_count"),
                GroupSortKey::TotalSize => flk!("images_with_qr_sort_by_total_size"),
                GroupSortKey::Similarity => flk!("images_with_qr_sort_by_similarity"),
                GroupSortKey::ModificationDate => flk!("images_with_qr_sort_by_modified_date"),
                GroupSortKey::QrCount => flk!("images_with_qr_sort_by_qr_count"),
                GroupSortKey::Dimensions => flk!("images_with_qr_sort_by_dimensions"),
                GroupSortKey::Checked => flk!("images_with_qr_sort_by_checked"),
            };
            label.into()
        })
        .collect()
}

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_images_with_qr_group_sort_changed(move || {
        let app = weak.upgrade().expect("MainWindow dropped while its callback is still live");
        apply_group_sort(&app);
    });
}

pub(crate) fn reset_sort_state(app: &MainWindow) {
    let state = app.global::<GuiState>();
    state.set_images_with_qr_sort_mode(SortColumnMode::None);
    state.set_images_with_qr_sort_column(-1);
    state.set_images_with_qr_group_sort_index(GroupSortKey::ArchivePath.index());
    state.set_images_with_qr_group_sort_descending(false);
}

pub(crate) fn on_column_sort_changed(app: &MainWindow, mode: SortColumnMode, column_idx: i32) {
    if app.global::<GuiState>().get_active_tab() != ActiveTab::ImagesWithQr {
        return;
    }
    let Some(key) = GroupSortKey::for_column(column_idx) else {
        return;
    };
    let state = app.global::<GuiState>();
    state.set_images_with_qr_group_sort_index(key.index());
    state.set_images_with_qr_group_sort_descending(mode == SortColumnMode::Descending);
}

pub(crate) fn sort_rows_from_state(app: &MainWindow, rows: Vec<SingleMainListModel>) -> Vec<SingleMainListModel> {
    let state = app.global::<GuiState>();
    let key = GroupSortKey::from_index(state.get_images_with_qr_group_sort_index());
    let descending = state.get_images_with_qr_group_sort_descending();
    sort_grouped_rows(rows, key, descending)
}

pub(crate) fn sort_rows_by_column(rows: Vec<SingleMainListModel>, mode: SortColumnMode, column_idx: i32) -> Vec<SingleMainListModel> {
    let Some(key) = GroupSortKey::for_column(column_idx) else {
        return rows;
    };
    sort_grouped_rows(rows, key, mode == SortColumnMode::Descending)
}

fn apply_group_sort(app: &MainWindow) {
    let active_tab = app.global::<GuiState>().get_active_tab();
    if active_tab != ActiveTab::ImagesWithQr {
        return;
    }
    let state = app.global::<GuiState>();
    let key = GroupSortKey::from_index(state.get_images_with_qr_group_sort_index());
    let descending = state.get_images_with_qr_group_sort_descending();
    state.set_images_with_qr_sort_mode(if descending { SortColumnMode::Descending } else { SortColumnMode::Ascending });
    state.set_images_with_qr_sort_column(key.column_index().unwrap_or(-1));

    let rows = active_tab.get_tool_model(app).iter().collect();
    let rows = sort_grouped_rows(rows, key, descending);
    let new_model = ModelRc::new(VecModel::from(rows));
    recalculate_small_selection_if_needed(&new_model, active_tab);
    active_tab.set_tool_model(app, new_model);
    app.invoke_reset_selection(active_tab);
    crate::features::thumbnail_grid::refresh_after_model_change(app);
}

pub(crate) fn sort_grouped_rows(rows: Vec<SingleMainListModel>, key: GroupSortKey, descending: bool) -> Vec<SingleMainListModel> {
    let mut groups = group_rows(rows);
    groups.sort_by(|(left_header, left_members), (right_header, right_members)| {
        let ordering = compare_groups(left_header, left_members, right_header, right_members, key);
        if descending { ordering.reverse() } else { ordering }
    });
    for (_, members) in &mut groups {
        if key != GroupSortKey::PageCount {
            members.sort_by(|left, right| {
                let ordering = compare_members(left, right, key);
                if descending { ordering.reverse() } else { ordering }
            });
        }
    }
    groups.into_iter().flat_map(|(header, members)| std::iter::once(header).chain(members)).collect()
}

fn group_rows(items: Vec<SingleMainListModel>) -> Vec<(SingleMainListModel, Vec<SingleMainListModel>)> {
    let mut groups = Vec::new();
    let mut current_header: Option<SingleMainListModel> = None;
    let mut current_group: Vec<SingleMainListModel> = Vec::new();
    for item in items {
        if item.header_row {
            if let Some(header) = current_header.take() {
                assert!(!current_group.is_empty());
                groups.push((header, mem::take(&mut current_group)));
            } else {
                assert!(current_group.is_empty());
            }
            current_header = Some(item);
        } else {
            assert!(current_header.is_some());
            current_group.push(item);
        }
    }
    if let Some(header) = current_header {
        assert!(!current_group.is_empty());
        groups.push((header, current_group));
    } else {
        assert!(current_group.is_empty());
    }
    groups
}

fn compare_groups(
    left_header: &SingleMainListModel,
    left_members: &[SingleMainListModel],
    right_header: &SingleMainListModel,
    right_members: &[SingleMainListModel],
    key: GroupSortKey,
) -> Ordering {
    match key {
        GroupSortKey::ArchivePath => group_archive_path(left_header, left_members).cmp(&group_archive_path(right_header, right_members)),
        GroupSortKey::QrContent => str_at(left_header, StrDataImagesWithQr::Payload).cmp(&str_at(right_header, StrDataImagesWithQr::Payload)),
        GroupSortKey::QrCount => int_at(left_header, IntDataImagesWithQr::PayloadCount).cmp(&int_at(right_header, IntDataImagesWithQr::PayloadCount)),
        GroupSortKey::PageCount => left_members.len().cmp(&right_members.len()),
        GroupSortKey::TotalSize => total_size(left_members).cmp(&total_size(right_members)),
        GroupSortKey::Similarity => min_similarity(left_header, left_members).cmp(&min_similarity(right_header, right_members)),
        GroupSortKey::ModificationDate => max_modified(left_members).cmp(&max_modified(right_members)),
        GroupSortKey::Dimensions => max_pixels(left_members).cmp(&max_pixels(right_members)),
        GroupSortKey::Checked => checked_count(left_members).cmp(&checked_count(right_members)),
    }
}

fn compare_members(left: &SingleMainListModel, right: &SingleMainListModel, key: GroupSortKey) -> Ordering {
    match key {
        GroupSortKey::ArchivePath => str_at(left, StrDataImagesWithQr::Path).cmp(&str_at(right, StrDataImagesWithQr::Path)),
        GroupSortKey::QrContent => str_at(left, StrDataImagesWithQr::Payload).cmp(&str_at(right, StrDataImagesWithQr::Payload)),
        GroupSortKey::QrCount => int_at(left, IntDataImagesWithQr::PayloadCount).cmp(&int_at(right, IntDataImagesWithQr::PayloadCount)),
        GroupSortKey::PageCount => Ordering::Equal,
        GroupSortKey::TotalSize => {
            pair_at(left, IntDataImagesWithQr::SizePart1, IntDataImagesWithQr::SizePart2).cmp(&pair_at(right, IntDataImagesWithQr::SizePart1, IntDataImagesWithQr::SizePart2))
        }
        GroupSortKey::Similarity => int_at(left, IntDataImagesWithQr::SimilarityValue).cmp(&int_at(right, IntDataImagesWithQr::SimilarityValue)),
        GroupSortKey::ModificationDate => pair_at(left, IntDataImagesWithQr::ModificationDatePart1, IntDataImagesWithQr::ModificationDatePart2).cmp(&pair_at(
            right,
            IntDataImagesWithQr::ModificationDatePart1,
            IntDataImagesWithQr::ModificationDatePart2,
        )),
        GroupSortKey::Dimensions => int_at(left, IntDataImagesWithQr::PixelCount).cmp(&int_at(right, IntDataImagesWithQr::PixelCount)),
        GroupSortKey::Checked => left.checked.cmp(&right.checked),
    }
}

fn group_archive_path(header: &SingleMainListModel, members: &[SingleMainListModel]) -> String {
    let header_path = str_at(header, StrDataImagesWithQr::Path);
    if !header_path.is_empty() {
        return header_path;
    }
    members
        .iter()
        .map(|row| str_at(row, StrDataImagesWithQr::Path))
        .filter(|path| !path.is_empty())
        .min()
        .unwrap_or_default()
}

fn total_size(members: &[SingleMainListModel]) -> u64 {
    members.iter().map(|row| pair_at(row, IntDataImagesWithQr::SizePart1, IntDataImagesWithQr::SizePart2)).sum()
}

fn min_similarity(header: &SingleMainListModel, members: &[SingleMainListModel]) -> i32 {
    members
        .iter()
        .map(|row| int_at(row, IntDataImagesWithQr::SimilarityValue))
        .min()
        .unwrap_or_else(|| int_at(header, IntDataImagesWithQr::SimilarityValue))
}

fn max_modified(members: &[SingleMainListModel]) -> u64 {
    members
        .iter()
        .map(|row| pair_at(row, IntDataImagesWithQr::ModificationDatePart1, IntDataImagesWithQr::ModificationDatePart2))
        .max()
        .unwrap_or(0)
}

fn max_pixels(members: &[SingleMainListModel]) -> i32 {
    members.iter().map(|row| int_at(row, IntDataImagesWithQr::PixelCount)).max().unwrap_or(0)
}

fn checked_count(members: &[SingleMainListModel]) -> usize {
    members.iter().filter(|row| row.checked).count()
}

fn str_at(row: &SingleMainListModel, index: StrDataImagesWithQr) -> String {
    row.val_str.iter().nth(index as usize).map(|value| value.to_string()).unwrap_or_default()
}

fn int_at(row: &SingleMainListModel, index: IntDataImagesWithQr) -> i32 {
    row.val_int.iter().nth(index as usize).unwrap_or(0)
}

fn pair_at(row: &SingleMainListModel, first: IntDataImagesWithQr, second: IntDataImagesWithQr) -> u64 {
    connect_i32_into_u64(int_at(row, first), int_at(row, second))
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, SharedString, VecModel};

    use super::*;
    use crate::common::{MAX_INT_DATA_IMAGES_WITH_QR, MAX_STR_DATA_IMAGES_WITH_QR, split_u64_into_i32s};

    fn header(path: &str, name: &str, payload: &str, payload_count: i32) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
        strings[StrDataImagesWithQr::Path as usize] = path.into();
        strings[StrDataImagesWithQr::Name as usize] = name.into();
        strings[StrDataImagesWithQr::Payload as usize] = payload.into();
        strings[StrDataImagesWithQr::PayloadCount as usize] = payload_count.to_string().into();
        let mut ints = vec![0; MAX_INT_DATA_IMAGES_WITH_QR];
        ints[IntDataImagesWithQr::PayloadCount as usize] = payload_count;
        SingleMainListModel {
            header_row: true,
            filled_header_row: false,
            val_str: ModelRc::new(VecModel::from(strings)),
            val_int: ModelRc::new(VecModel::from(ints)),
            ..Default::default()
        }
    }

    fn item(path: &str, name: &str, payload: &str, size: u64, checked: bool) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
        strings[StrDataImagesWithQr::Path as usize] = path.into();
        strings[StrDataImagesWithQr::Name as usize] = name.into();
        strings[StrDataImagesWithQr::Payload as usize] = payload.into();
        let size_split = split_u64_into_i32s(size);
        let mut ints = vec![0; MAX_INT_DATA_IMAGES_WITH_QR];
        ints[IntDataImagesWithQr::SizePart1 as usize] = size_split.0;
        ints[IntDataImagesWithQr::SizePart2 as usize] = size_split.1;
        SingleMainListModel {
            checked,
            val_str: ModelRc::new(VecModel::from(strings)),
            val_int: ModelRc::new(VecModel::from(ints)),
            ..Default::default()
        }
    }

    fn row_names(rows: &[SingleMainListModel]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                if row.header_row {
                    format!("H:{}", str_at(row, StrDataImagesWithQr::Path))
                } else {
                    str_at(row, StrDataImagesWithQr::Name)
                }
            })
            .collect()
    }

    #[test]
    fn group_sort_moves_whole_groups_and_keeps_them_adjacent() {
        let rows = vec![
            header("a.cbz", "a.cbz", "p", 1),
            item("a.cbz", "a1.png", "p", 10, false),
            item("a.cbz", "a2.png", "p", 20, false),
            header("b.cbz", "b.cbz", "q", 1),
            item("b.cbz", "b1.png", "q", 100, false),
        ];

        let sorted = sort_grouped_rows(rows, GroupSortKey::TotalSize, true);

        assert_eq!(
            row_names(&sorted),
            ["H:b.cbz", "b1.png", "H:a.cbz", "a2.png", "a1.png"],
            "the bigger group comes first and no header leaves its rows"
        );
    }

    #[test]
    fn group_sort_by_archive_orders_naturally() {
        let rows = vec![
            header("b.cbz", "b.cbz", "p", 1),
            item("b.cbz", "b1.png", "p", 10, false),
            header("a.cbz", "a.cbz", "p", 1),
            item("a.cbz", "a1.png", "p", 10, false),
        ];

        let sorted = sort_grouped_rows(rows, GroupSortKey::ArchivePath, false);

        assert_eq!(row_names(&sorted), ["H:a.cbz", "a1.png", "H:b.cbz", "b1.png"]);
    }

    #[test]
    fn a_reversed_sort_reverses_groups_too() {
        let rows = vec![
            header("a.cbz", "a.cbz", "p", 1),
            item("a.cbz", "a1.png", "p", 10, false),
            header("b.cbz", "b.cbz", "p", 1),
            item("b.cbz", "b1.png", "p", 10, false),
        ];

        let sorted = sort_grouped_rows(rows, GroupSortKey::ArchivePath, true);

        assert_eq!(row_names(&sorted), ["H:b.cbz", "b1.png", "H:a.cbz", "a1.png"]);
    }

    #[test]
    fn column_sort_maps_to_the_same_group_key() {
        assert_eq!(GroupSortKey::for_column(0), Some(GroupSortKey::Checked));
        assert_eq!(GroupSortKey::for_column(1), Some(GroupSortKey::Similarity));
        assert_eq!(GroupSortKey::for_column(2), Some(GroupSortKey::QrContent));
        assert_eq!(GroupSortKey::for_column(3), Some(GroupSortKey::QrCount));
        assert_eq!(GroupSortKey::for_column(4), Some(GroupSortKey::TotalSize));
        assert_eq!(GroupSortKey::for_column(5), Some(GroupSortKey::Dimensions));
        assert_eq!(GroupSortKey::for_column(6), Some(GroupSortKey::ArchivePath));
        assert_eq!(GroupSortKey::for_column(7), Some(GroupSortKey::ArchivePath));
        assert_eq!(GroupSortKey::for_column(8), Some(GroupSortKey::ModificationDate));
        assert_eq!(GroupSortKey::for_column(9), None);
        assert_eq!(GroupSortKey::from_index(GroupSortKey::PageCount.index()), GroupSortKey::PageCount);
        assert_eq!(GroupSortKey::TotalSize.column_index(), Some(4));
        assert_eq!(GroupSortKey::PageCount.column_index(), None);
    }

    #[test]
    fn page_count_sort_keeps_group_members_in_page_order() {
        let rows = vec![
            header("a.cbz", "a.cbz", "p", 2),
            item("a.cbz", "a1.png", "p", 10, false),
            item("a.cbz", "a2.png", "p", 10, false),
            header("b.cbz", "b.cbz", "p", 1),
            item("b.cbz", "b1.png", "p", 10, false),
        ];

        let sorted = sort_grouped_rows(rows, GroupSortKey::PageCount, true);

        assert_eq!(row_names(&sorted), ["H:a.cbz", "a1.png", "a2.png", "H:b.cbz", "b1.png"]);
    }

    #[test]
    fn sorting_by_checked_moves_groups_by_checked_count() {
        let rows = vec![
            header("a.cbz", "a.cbz", "p", 1),
            item("a.cbz", "a1.png", "p", 10, true),
            header("b.cbz", "b.cbz", "p", 1),
            item("b.cbz", "b1.png", "p", 10, false),
        ];

        let sorted = sort_grouped_rows(rows, GroupSortKey::Checked, true);

        assert_eq!(row_names(&sorted), ["H:a.cbz", "a1.png", "H:b.cbz", "b1.png"]);
    }
}
