use std::thread;

use czkawka_core::common::consts::DEFAULT_THREAD_SIZE;
use czkawka_core::common::format_time;
use czkawka_core::common::tool_data::CommonData;
use czkawka_core::common::traits::{ResultEntry, Search};
use czkawka_core::tools::similar_images::GeometricInvariance;
use czkawka_core::tools::similar_images_antidupl::{SimilarImagesAntiDupl, SimilarImagesAntiDuplEntry, SimilarImagesAntiDuplParameters};
use humansize::{BINARY, format_size};
use slint::{ComponentHandle, SharedString, Weak};

use crate::common::{MAX_INT_DATA_SIMILAR_IMAGES, MAX_STR_DATA_SIMILAR_IMAGES, split_u64_into_i32s};
use crate::connect_scan::{
    MessagesData, PlainRow, RowContent, ScanData, get_dt_timestamp_string, get_text_messages, grouped_rows, reset_selection_at_end, rows_into_model, set_common_settings,
};
use crate::features::similar_images_antidupl::path_configs_store;
use crate::{ActiveTab, GuiState, MainWindow, flk};

pub(crate) fn scan_similar_images_antidupl(app: Weak<MainWindow>, scan_data: ScanData) {
    // fork: similar-images-antidupl - a new scan replaces the results every undo entry points at
    if let Some(window) = app.upgrade() {
        crate::features::similar_images_antidupl::actions::finalize_pending(&window);
    }
    crate::features::similar_images_antidupl::compare::clear_cache();
    thread::Builder::new()
        .stack_size(DEFAULT_THREAD_SIZE)
        .spawn(move || {
            let custom = &scan_data.custom_settings;
            let invariance = if custom.similar_images_antidupl_detect_transformations {
                GeometricInvariance::MirrorFlipRotate90
            } else {
                GeometricInvariance::Off
            };
            let params = SimilarImagesAntiDuplParameters::new(
                f64::from(custom.similar_images_antidupl_current_difference),
                32,
                invariance,
                true,
                custom.similar_images_antidupl_ignore_same_size,
                custom.similar_images_antidupl_ignore_same_resolution,
                image::imageops::FilterType::Lanczos3,
            );
            let mut tool = SimilarImagesAntiDupl::new(params);
            set_common_settings(&mut tool, custom, &scan_data.stop_flag);
            let (groups, rules) = custom.similar_images_antidupl_path_config.to_core();
            tool.set_path_config(&groups, &rules);
            path_configs_store::auto_save(custom);

            tool.search(&scan_data.stop_flag, Some(&scan_data.progress_sender));

            let (critical, messages) = get_text_messages(&tool);
            let stopped_search = tool.get_stopped_search();
            let groups = tool.get_groups().clone();
            let compare_groups = groups.clone();
            let prepare_compare_groups = custom.similar_images_antidupl_prepare_compare_groups;
            let info = tool.get_information();
            let mut display_groups = groups.clone();
            crate::features::similar_images_antidupl::ignore::filter_groups(&mut display_groups);
            let items_found: usize = display_groups.iter().map(|group| group.len().saturating_sub(1)).sum();
            let group_count = display_groups.len();
            crate::features::similar_images_antidupl::quality::set_from_groups(&groups);
            crate::features::similar_images_antidupl::history::save_scan(&tool, &scan_data);
            scan_data.shared_models.lock().expect("Mutex poisoned").shared_similar_images_antidupl_state = Some(tool);

            let messages_data = MessagesData { critical, messages };
            let rows = rows_from_groups(groups);

            let _ = app.upgrade_in_event_loop(move |app| {
                app.set_similar_images_antidupl_model(rows_into_model(rows));
                if prepare_compare_groups {
                    crate::features::similar_images_antidupl::compare::set_groups(&app, compare_groups);
                }
                crate::features::thumbnail_grid::thumbnails::reset_for_model(&app);
                crate::features::thumbnail_grid::grid::rebuild(&app);
                crate::features::similar_images_antidupl::history::refresh_estimate(&app);
                if let Some(critical) = messages_data.critical {
                    app.invoke_scan_ended(critical.into());
                } else {
                    if !stopped_search && scan_data.basic_settings.play_audio_on_scan_completion {
                        scan_data.audio_player.play_scan_completed();
                    }
                    let result_message = flk!(
                        "rust_found_similar_images",
                        items_found = items_found,
                        groups = group_count,
                        time = format_time(info.scanning_time)
                    );
                    if !stopped_search && scan_data.basic_settings.show_notification_on_scan_completion {
                        crate::notification_manager::send_scan_completed_notification("Similar Images (AntiDupl)", &result_message);
                    }
                    app.invoke_scan_ended(result_message.into());
                }
                app.global::<GuiState>().set_info_text(messages_data.messages.into());
                reset_selection_at_end(&app, ActiveTab::SimilarImagesAntiDupl);
            });
        })
        .expect("Cannot start thread - not much we can do here");
}

pub(crate) fn rows_from_groups(mut groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) -> Vec<PlainRow> {
    crate::features::similar_images_antidupl::ignore::filter_groups(&mut groups);
    grouped_rows(groups.into_iter().map(|group| (None, group)).collect(), |entry| prepare_data_model(&entry))
}

fn prepare_data_model(entry: &SimilarImagesAntiDuplEntry) -> RowContent {
    let (directory, file) = czkawka_core::common::split_path(entry.get_path());
    let strings: [SharedString; MAX_STR_DATA_SIMILAR_IMAGES] = [
        format!("{:.2}%", f64::from(entry.difference) / 1000.0).into(),
        format_size(entry.size, BINARY).into(),
        format!("{}x{}", entry.width, entry.height).into(),
        file.into(),
        directory.into(),
        get_dt_timestamp_string(entry.modified_date).into(),
    ];
    let modification = split_u64_into_i32s(entry.modified_date);
    let size = split_u64_into_i32s(entry.size);
    let ints: [i32; MAX_INT_DATA_SIMILAR_IMAGES] = [
        modification.0,
        modification.1,
        size.0,
        size.1,
        entry.width as i32,
        entry.height as i32,
        (entry.width as u64 * entry.height as u64) as i32,
        entry.difference as i32,
    ];
    (strings.to_vec(), ints.to_vec())
}
