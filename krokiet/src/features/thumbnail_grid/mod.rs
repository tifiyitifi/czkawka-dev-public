use std::path::PathBuf;

use slint::{ComponentHandle, Model, ModelRc};

use crate::common::{StrDataImagesWithQr, StrDataSimilarImages};
use crate::{ActiveTab, GuiState, MainWindow, SingleMainListModel};

pub(crate) mod details;
pub(crate) mod grid;
pub(crate) mod keyboard;
pub(crate) mod list_anchor;
pub(crate) mod locate;
pub(crate) mod rows_diff;
pub(crate) mod thumbnails;
pub(crate) mod viewport;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GridTool {
    SimilarImages,
    SimilarImagesAntiDupl,
    ImagesWithQr,
}

/// Bounded identity window kept around the viewport before a result model changes.
pub(crate) const ANCHOR_FALLBACK_KEYS: usize = 4096;

impl GridTool {
    pub(crate) fn active_tab(self) -> ActiveTab {
        match self {
            Self::SimilarImages => ActiveTab::SimilarImages,
            Self::SimilarImagesAntiDupl => ActiveTab::SimilarImagesAntiDupl,
            Self::ImagesWithQr => ActiveTab::ImagesWithQr,
        }
    }
}

pub(crate) fn connect(app: &MainWindow) {
    thumbnails::connect(app);
    grid::connect(app);
    locate::connect(app);
}

pub(crate) fn active_tool(app: &MainWindow) -> Option<GridTool> {
    match app.global::<GuiState>().get_active_tab() {
        ActiveTab::SimilarImages => Some(GridTool::SimilarImages),
        ActiveTab::SimilarImagesAntiDupl => Some(GridTool::SimilarImagesAntiDupl),
        ActiveTab::ImagesWithQr => Some(GridTool::ImagesWithQr),
        _ => None,
    }
}

pub(crate) fn model(app: &MainWindow, tool: GridTool) -> ModelRc<SingleMainListModel> {
    match tool {
        GridTool::SimilarImages => app.get_similar_images_model(),
        GridTool::SimilarImagesAntiDupl => app.get_similar_images_antidupl_model(),
        GridTool::ImagesWithQr => app.get_images_with_qr_model(),
    }
}

pub(crate) struct GridColumns {
    pub(crate) name: usize,
    pub(crate) path: usize,
    pub(crate) payload: Option<usize>,
    pub(crate) similarity: usize,
    pub(crate) size: usize,
    pub(crate) resolution: usize,
    pub(crate) modified: usize,
}

pub(crate) fn columns(tool: GridTool) -> GridColumns {
    match tool {
        GridTool::SimilarImages | GridTool::SimilarImagesAntiDupl => GridColumns {
            name: StrDataSimilarImages::Name as usize,
            path: StrDataSimilarImages::Path as usize,
            payload: None,
            similarity: StrDataSimilarImages::Similarity as usize,
            size: StrDataSimilarImages::Size as usize,
            resolution: StrDataSimilarImages::Resolution as usize,
            modified: StrDataSimilarImages::ModificationDate as usize,
        },
        GridTool::ImagesWithQr => GridColumns {
            name: StrDataImagesWithQr::Name as usize,
            path: StrDataImagesWithQr::Path as usize,
            payload: Some(StrDataImagesWithQr::Payload as usize),
            similarity: StrDataImagesWithQr::Similarity as usize,
            size: StrDataImagesWithQr::Size as usize,
            resolution: StrDataImagesWithQr::Resolution as usize,
            modified: StrDataImagesWithQr::ModificationDate as usize,
        },
    }
}

pub(crate) fn tool_model(app: &MainWindow) -> Option<(GridTool, ModelRc<SingleMainListModel>)> {
    let tool = active_tool(app)?;
    Some((tool, model(app, tool)))
}

pub(crate) fn grid_enabled(app: &MainWindow, tab: ActiveTab) -> bool {
    let settings = app.global::<crate::Settings>();
    match tab {
        ActiveTab::SimilarImages => settings.get_similar_images_grid_view(),
        ActiveTab::SimilarImagesAntiDupl => settings.get_similar_images_antidupl_grid_view(),
        ActiveTab::ImagesWithQr => settings.get_images_with_qr_grid_view(),
        _ => false,
    }
}

pub(crate) fn refresh_on_tab_change(app: &MainWindow) {
    let tab = app.global::<GuiState>().get_active_tab();
    if grid_enabled(app, tab) {
        thumbnails::reset_for_model(app);
        grid::rebuild(app);
    }
}

pub(crate) fn refresh_after_scan(app: &MainWindow, tab: ActiveTab) {
    if tab == app.global::<GuiState>().get_active_tab() {
        refresh_on_tab_change(app);
    }
}

pub(crate) fn refresh_after_model_change(app: &MainWindow) {
    let tab = app.global::<GuiState>().get_active_tab();
    if grid_enabled(app, tab) {
        thumbnails::reset_for_model(app);
        grid::rebuild(app);
    } else {
        // fork: thumbnail-grid - the list has no rebuild step, restore its anchor directly
        viewport::restore(app);
    }
}

pub(crate) fn refresh_texts(app: &MainWindow) {
    let tab = app.global::<GuiState>().get_active_tab();
    if grid_enabled(app, tab) {
        grid::rebuild_keep_view(app);
    }
}

pub(crate) fn row_path(model: &ModelRc<SingleMainListModel>, tool: GridTool, index: usize) -> Option<PathBuf> {
    let row = model.row_data(index)?;
    if row.header_row {
        return None;
    }
    if tool == GridTool::ImagesWithQr {
        let preview = row.val_str.row_data(StrDataImagesWithQr::PreviewPath as usize)?;
        return (!preview.is_empty()).then(|| PathBuf::from(preview.to_string()));
    }
    let columns = columns(tool);
    let directory = row.val_str.row_data(columns.path)?;
    let name = row.val_str.row_data(columns.name)?;
    Some(PathBuf::from(format!("{directory}/{name}")))
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, SharedString, VecModel};

    use super::*;
    use crate::common::MAX_STR_DATA_IMAGES_WITH_QR;

    fn qr_row(path: &str, name: &str, preview: &str) -> SingleMainListModel {
        let mut values = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
        values[StrDataImagesWithQr::Path as usize] = path.into();
        values[StrDataImagesWithQr::Name as usize] = name.into();
        values[StrDataImagesWithQr::PreviewPath as usize] = preview.into();
        SingleMainListModel {
            val_str: ModelRc::new(VecModel::from(values)),
            ..Default::default()
        }
    }

    #[test]
    fn grid_columns_follow_the_tool_string_enums() {
        let qr = columns(GridTool::ImagesWithQr);
        assert_eq!(qr.name, StrDataImagesWithQr::Name as usize);
        assert_eq!(qr.path, StrDataImagesWithQr::Path as usize);
        assert_eq!(qr.payload, Some(StrDataImagesWithQr::Payload as usize));
        assert_eq!(qr.modified, StrDataImagesWithQr::ModificationDate as usize);

        let similar = columns(GridTool::SimilarImages);
        assert_eq!(similar.name, StrDataSimilarImages::Name as usize);
        assert_eq!(similar.path, StrDataSimilarImages::Path as usize);
        assert_eq!(similar.payload, None);
        assert_eq!(similar.modified, StrDataSimilarImages::ModificationDate as usize);
    }

    #[test]
    fn qr_archive_rows_use_the_extracted_preview() {
        let model = ModelRc::new(VecModel::from(vec![qr_row("book.cbz", "pages/001.png", "/tmp/preview.png")]));
        assert_eq!(row_path(&model, GridTool::ImagesWithQr, 0), Some(PathBuf::from("/tmp/preview.png")));
    }

    #[test]
    fn qr_archive_rows_without_a_preview_have_no_path() {
        let model = ModelRc::new(VecModel::from(vec![qr_row("book.cbz", "pages/001.png", "")]));
        assert_eq!(row_path(&model, GridTool::ImagesWithQr, 0), None);
    }
}
