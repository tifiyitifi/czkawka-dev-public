use log::error;
use slint::{ComponentHandle, Model};

use crate::{ActiveTab, Callabler, GuiState, MainWindow};

pub(crate) fn connect_on_open_item(app: &MainWindow) {
    app.global::<Callabler>().on_open_item(move |path| {
        open_item_simple(path.as_str());
    });
    app.global::<Callabler>().on_open_parent(move |path| {
        let Some(parent_path) = std::path::Path::new(&path).parent() else {
            return error!("Failed to get parent path for \"{path}\"");
        };
        open_item_simple(&parent_path.to_string_lossy());
    });
}

fn open_item_simple(path_to_open: &str) {
    if let Err(e) = open::that_detached(path_to_open) {
        error!("Failed to open file: {e}");
    }
}

fn open_item(app: &MainWindow, items_path_str: &[usize], id: usize) {
    let active_tab = app.global::<GuiState>().get_active_tab();
    let model = active_tab.get_tool_model(app);
    let model_data = model
        .row_data(id)
        .unwrap_or_else(|| panic!("Failed to get row data with id {id}, with model {} items", model.row_count()));

    let get_debug_crash_data = || {
        format!(
            "Model data str - {} - cannot find path/name at index/es - {:?}, active tab - {active_tab:?}",
            model_data.val_str.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(", "),
            items_path_str
        )
    };

    // fork: images-with-qr - a member is not a filesystem path, so open its archive instead.
    let archive_member = active_tab == ActiveTab::ImagesWithQr && app.global::<GuiState>().get_images_with_qr_archive_mode();
    let path_to_open = if archive_member || items_path_str.len() == 1 {
        format!(
            "{}",
            model_data.val_str.iter().nth(items_path_str[0]).unwrap_or_else(|| panic!("{}", get_debug_crash_data()))
        )
    } else {
        format!(
            "{}/{}",
            model_data.val_str.iter().nth(items_path_str[0]).unwrap_or_else(|| panic!("{}", get_debug_crash_data())),
            model_data.val_str.iter().nth(items_path_str[1]).unwrap_or_else(|| panic!("{}", get_debug_crash_data()))
        )
    };
    open_item_simple(&path_to_open);
}

pub(crate) fn open_provided_item(app: &MainWindow) {
    let a = app.as_weak();
    app.global::<Callabler>().on_row_open_item_with_index(move |idx| {
        let app = a.upgrade().expect("Failed to upgrade app :(");
        let active_tab = app.global::<GuiState>().get_active_tab();

        // fork: similar-images-antidupl
        if active_tab == crate::ActiveTab::SimilarImagesAntiDupl {
            crate::connect_compare::open_compare_for_row(&app, idx as usize);
        } else {
            open_item(&app, &[active_tab.get_str_path_idx(), active_tab.get_str_name_idx()], idx as usize);
        }
    });
}

// fork: result-reveal
pub(crate) fn open_provided_reveal_item(app: &MainWindow) {
    let a = app.as_weak();
    app.global::<Callabler>().on_row_reveal_item_with_index(move |idx| {
        let app = a.upgrade().expect("Failed to upgrade app :(");
        let active_tab = app.global::<GuiState>().get_active_tab();
        let archive_mode = app.global::<GuiState>().get_images_with_qr_archive_mode();
        let model = active_tab.get_tool_model(&app);
        let target = crate::features::result_reveal::reveal_target(&model, active_tab, archive_mode, idx.max(0) as usize);
        match target {
            Some(path) => crate::features::result_reveal::reveal_in_file_manager(&path),
            None => log::warn!("No file to reveal for row {idx} in {active_tab:?}"),
        }
    });
}

pub(crate) fn open_provided_parent_item(app: &MainWindow) {
    let a = app.as_weak();
    app.global::<Callabler>().on_row_open_parent_item_with_index(move |idx| {
        let app = a.upgrade().expect("Failed to upgrade app :(");
        let active_tab = app.global::<GuiState>().get_active_tab();

        // fork: images-with-qr - a member's path is its archive, so open the archive's folder.
        if active_tab == ActiveTab::ImagesWithQr && app.global::<GuiState>().get_images_with_qr_archive_mode() {
            let model = active_tab.get_tool_model(&app);
            if let Some(row) = model.row_data(idx as usize)
                && let Some(archive) = row.val_str.iter().nth(active_tab.get_str_path_idx())
                && let Some(parent) = std::path::Path::new(archive.as_str()).parent()
            {
                open_item_simple(&parent.to_string_lossy());
                return;
            }
        }

        open_item(&app, &[active_tab.get_str_path_idx()], idx as usize);
    });
}
