use std::path::Path;

use slint::{ComponentHandle, Model, ModelRc};

use super::{GridTool, grid_enabled, row_path, tool_model, viewport};
use crate::{Callabler, GuiState, MainWindow, SingleMainListModel};

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_locate_preview(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        locate_preview(&app);
    });
}

fn locate_preview(app: &MainWindow) {
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let Some(index) = preview_row_index(app, tool, &model) else {
        return;
    };
    if grid_enabled(app, tool.active_tab()) {
        viewport::scroll_to_item(app, tool, index as i32);
    } else {
        app.invoke_locate_row(index as i32);
    }
}

fn preview_row_index(app: &MainWindow, tool: GridTool, model: &ModelRc<SingleMainListModel>) -> Option<usize> {
    let preview = app.global::<GuiState>().get_preview_image_path();
    if preview.is_empty() {
        return None;
    }
    matching_row_index(model, tool, Path::new(preview.as_str()))
        .or_else(|| (0..model.row_count()).find(|&index| model.row_data(index).is_some_and(|row| row.focused_row && !row.header_row)))
}

fn matching_row_index(model: &ModelRc<SingleMainListModel>, tool: GridTool, preview: &Path) -> Option<usize> {
    (0..model.row_count()).find(|&index| row_path(model, tool, index).as_deref() == Some(preview))
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, SharedString, VecModel};

    use super::*;
    use crate::common::{MAX_STR_DATA_IMAGES_WITH_QR, MAX_STR_DATA_SIMILAR_IMAGES, StrDataImagesWithQr, StrDataSimilarImages};

    fn similar_row(path: &str, name: &str) -> SingleMainListModel {
        let mut values = vec![SharedString::default(); MAX_STR_DATA_SIMILAR_IMAGES];
        values[StrDataSimilarImages::Path as usize] = path.into();
        values[StrDataSimilarImages::Name as usize] = name.into();
        SingleMainListModel {
            val_str: ModelRc::new(VecModel::from(values)),
            ..Default::default()
        }
    }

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
    fn a_similar_image_is_found_by_its_folder_and_name() {
        let model = ModelRc::new(VecModel::from(vec![similar_row("/pics", "a.jpg"), similar_row("/pics", "b.jpg")]));
        assert_eq!(matching_row_index(&model, GridTool::SimilarImages, Path::new("/pics/b.jpg")), Some(1));
        assert_eq!(matching_row_index(&model, GridTool::SimilarImages, Path::new("/pics/c.jpg")), None);
    }

    #[test]
    fn a_qr_archive_member_is_found_by_its_extracted_preview() {
        let model = ModelRc::new(VecModel::from(vec![
            qr_row("book.cbz", "pages/001.png", "/tmp/preview-1.png"),
            qr_row("book.cbz", "pages/002.png", "/tmp/preview-2.png"),
        ]));
        assert_eq!(matching_row_index(&model, GridTool::ImagesWithQr, Path::new("/tmp/preview-2.png")), Some(1));
    }

    #[test]
    fn a_qr_image_without_an_archive_uses_its_full_path() {
        let model = ModelRc::new(VecModel::from(vec![qr_row("/pics", "code.png", "/pics/code.png")]));
        assert_eq!(matching_row_index(&model, GridTool::ImagesWithQr, Path::new("/pics/code.png")), Some(0));
    }
}
