use slint::Model;

use super::{GridTool, columns};
use crate::SingleMainListModel;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RowDetails {
    pub(crate) valid: bool,
    pub(crate) title: String,
    pub(crate) path: String,
    pub(crate) payload: String,
    pub(crate) meta: String,
}

impl RowDetails {
    pub(crate) fn none() -> Self {
        Self {
            valid: false,
            title: String::new(),
            path: String::new(),
            payload: String::new(),
            meta: String::new(),
        }
    }
}

pub(crate) fn details_for_row(tool: GridTool, row: &SingleMainListModel) -> RowDetails {
    if row.header_row {
        return RowDetails::none();
    }
    let columns = columns(tool);
    let meta = [columns.similarity, columns.size, columns.resolution, columns.modified]
        .into_iter()
        .map(|index| string_at(row, index))
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    RowDetails {
        valid: true,
        title: string_at(row, columns.name),
        path: string_at(row, columns.path),
        payload: columns.payload.map(|index| string_at(row, index)).unwrap_or_default(),
        meta,
    }
}

pub(crate) fn header_subtext(tool: GridTool, row: Option<&SingleMainListModel>) -> String {
    let Some(row) = row else {
        return String::new();
    };
    let columns = columns(tool);
    let payload = columns.payload.map(|index| string_at(row, index)).unwrap_or_default();
    if tool == GridTool::ImagesWithQr {
        let name = string_at(row, columns.name);
        if !name.is_empty() && !payload.is_empty() {
            return format!("{name} · {payload}");
        }
        if !name.is_empty() {
            return name;
        }
    }
    payload
}

fn string_at(row: &SingleMainListModel, index: usize) -> String {
    row.val_str.row_data(index).map(|value| value.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, SharedString, VecModel};

    use super::*;
    use crate::common::{StrDataImagesWithQr, StrDataSimilarImages};

    fn row(values: &[(usize, &str)]) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); 9];
        for (index, value) in values {
            strings[*index] = (*value).into();
        }
        SingleMainListModel {
            val_str: ModelRc::new(VecModel::from(strings)),
            ..Default::default()
        }
    }

    #[test]
    fn qr_details_keep_name_path_payload_and_meta() {
        let row = row(&[
            (StrDataImagesWithQr::Similarity as usize, "92%"),
            (StrDataImagesWithQr::Payload as usize, "https://example.com"),
            (StrDataImagesWithQr::Size as usize, "1.2 MB"),
            (StrDataImagesWithQr::Resolution as usize, "1920x1080"),
            (StrDataImagesWithQr::Name as usize, "photo.png"),
            (StrDataImagesWithQr::Path as usize, "C:/tmp"),
            (StrDataImagesWithQr::ModificationDate as usize, "2026-01-02 03:04"),
        ]);
        let details = details_for_row(GridTool::ImagesWithQr, &row);
        assert!(details.valid);
        assert_eq!(details.title, "photo.png");
        assert_eq!(details.path, "C:/tmp");
        assert_eq!(details.payload, "https://example.com");
        assert_eq!(details.meta, "92% · 1.2 MB · 1920x1080 · 2026-01-02 03:04");
    }

    #[test]
    fn similar_details_have_no_payload() {
        let row = row(&[
            (StrDataSimilarImages::Similarity as usize, "88%"),
            (StrDataSimilarImages::Size as usize, "2.0 MB"),
            (StrDataSimilarImages::Resolution as usize, "800x600"),
            (StrDataSimilarImages::Name as usize, "copy.png"),
            (StrDataSimilarImages::Path as usize, "photos"),
        ]);
        let details = details_for_row(GridTool::SimilarImagesAntiDupl, &row);
        assert!(details.valid);
        assert_eq!(details.title, "copy.png");
        assert_eq!(details.path, "photos");
        assert_eq!(details.payload, "");
        assert_eq!(details.meta, "88% · 2.0 MB · 800x600");
    }

    #[test]
    fn header_rows_have_no_details() {
        let mut row = row(&[]);
        row.header_row = true;
        assert_eq!(details_for_row(GridTool::ImagesWithQr, &row), RowDetails::none());
    }

    #[test]
    fn qr_header_subtext_is_the_payload() {
        let row = row(&[(StrDataImagesWithQr::Payload as usize, "a | b")]);
        assert_eq!(header_subtext(GridTool::ImagesWithQr, Some(&row)), "a | b");
        assert_eq!(header_subtext(GridTool::SimilarImages, Some(&row)), "");
        assert_eq!(header_subtext(GridTool::ImagesWithQr, None), "");
    }

    #[test]
    fn qr_archive_header_subtext_prefers_the_archive_name() {
        let row = row(&[(StrDataImagesWithQr::Name as usize, "book.cbz"), (StrDataImagesWithQr::Payload as usize, "a | b")]);
        assert_eq!(header_subtext(GridTool::ImagesWithQr, Some(&row)), "book.cbz · a | b");
    }
}
