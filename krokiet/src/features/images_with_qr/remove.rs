use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::Sender;
use czkawka_core::common::progress_data::ProgressData;
use czkawka_core::tools::images_with_qr::ArchiveMemberRefresh;
use czkawka_core::tools::images_with_qr::archive::ArchiveMember;
use czkawka_core::tools::images_with_qr::rewrite::{ArchiveDeletionOutcome, ArchiveDeletionPlan, execute_removals, plan_removals};
use humansize::{BINARY, format_size};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::common::{IntDataImagesWithQr, StrDataImagesWithQr, connect_i32_into_u64};
use crate::features::thumbnail_grid::{GridTool, grid, grid_enabled, rows_diff, viewport};
use crate::shared_models::SharedModels;
use crate::{ActiveTab, GuiState, MainWindow, SingleMainListModel, flk};

type PlanSlot = Arc<Mutex<Option<Vec<ArchiveDeletionPlan>>>>;

pub(crate) fn connect_archive_removal(
    app: &MainWindow,
    progress_sender: Sender<ProgressData>,
    stop_flag: Arc<std::sync::atomic::AtomicBool>,
    shared_models: Arc<Mutex<SharedModels>>,
) {
    let plans: PlanSlot = Arc::new(Mutex::new(None));
    connect_prepare(app, Arc::clone(&plans));
    connect_execute(app, plans, progress_sender, stop_flag, shared_models);
}

fn connect_prepare(app: &MainWindow, plans: PlanSlot) {
    let weak = app.as_weak();
    app.global::<crate::Callabler>().on_prepare_archive_removal(move || {
        let app = weak.upgrade().expect("MainWindow dropped while its callback is still live");
        if !archive_mode_is_active(&app) {
            return;
        }

        let members = match checked_archive_members(&app) {
            Ok(members) if members.is_empty() => {
                app.invoke_show_error_popup(flk!("rust_archive_removal_no_selection").into());
                return;
            }
            Ok(members) => members,
            Err(error) => {
                app.invoke_show_error_popup(error.into());
                return;
            }
        };
        let planned = match plan_removals(&members) {
            Ok(planned) => planned,
            Err(error) => {
                app.invoke_show_error_popup(error.into());
                return;
            }
        };
        app.global::<crate::Translations>()
            .set_remove_archive_members_confirmation_text(plan_confirmation(&planned).into());
        *plans.lock().expect("Archive removal plan mutex poisoned") = Some(planned);
        app.invoke_show_archive_removal_popup();
    });
}

fn connect_execute(
    app: &MainWindow,
    plans: PlanSlot,
    progress_sender: Sender<ProgressData>,
    stop_flag: Arc<std::sync::atomic::AtomicBool>,
    shared_models: Arc<Mutex<SharedModels>>,
) {
    let weak = app.as_weak();
    app.global::<crate::Callabler>().on_remove_archive_members(move || {
        let Some(plans) = plans.lock().expect("Archive removal plan mutex poisoned").take() else {
            return;
        };
        let app = weak.upgrade().expect("MainWindow dropped while its callback is still live");
        if !archive_mode_is_active(&app) {
            return;
        }

        stop_flag.store(false, Ordering::Relaxed);
        app.set_processing(true);
        app.set_stop_requested(false);
        app.global::<GuiState>().set_info_text(SharedString::default());

        let weak = weak.clone();
        let stop_flag = Arc::clone(&stop_flag);
        let progress_sender = progress_sender.clone();
        let shared_models = Arc::clone(&shared_models);
        thread::Builder::new()
            .stack_size(czkawka_core::common::consts::DEFAULT_THREAD_SIZE)
            .spawn(move || {
                let outcomes = execute_removals(&plans, &stop_flag, Some(&progress_sender));
                let (refreshes, unrefreshable) = refreshes_from_outcomes(&plans, &outcomes);
                let (summary, mut details, _changed) = summarize_outcomes(&outcomes);
                if unrefreshable {
                    details.push('\n');
                    details.push_str(&flk!("rust_archive_removal_rescan_needed"));
                }
                let _ = weak.upgrade_in_event_loop(move |app| {
                    if !refreshes.is_empty() {
                        refresh_results(&app, &refreshes, &shared_models);
                    }
                    app.global::<GuiState>().set_info_text(details.into());
                    app.invoke_processing_ended(summary.into());
                });
            })
            .expect("Cannot start the archive removal thread");
    });
}

fn refreshes_from_outcomes(plans: &[ArchiveDeletionPlan], outcomes: &[ArchiveDeletionOutcome]) -> (Vec<ArchiveMemberRefresh>, bool) {
    let mut refreshes = Vec::new();
    let mut unrefreshable = false;

    for outcome in outcomes {
        let (archive, trashed) = match outcome {
            ArchiveDeletionOutcome::Removed { archive, .. } => (archive, false),
            ArchiveDeletionOutcome::TrashedWholeArchive { archive, .. } => (archive, true),
            _ => continue,
        };
        let Some(plan) = plans.iter().find(|plan| &plan.archive_path == archive) else {
            unrefreshable = true;
            continue;
        };
        let new_archive_path = plan.converted_path.clone().unwrap_or_else(|| archive.clone());
        let (archive_size, modified_date) = if trashed {
            (0, 0)
        } else {
            match std::fs::metadata(&new_archive_path) {
                Ok(metadata) => (
                    metadata.len(),
                    metadata
                        .modified()
                        .ok()
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |duration| duration.as_secs()),
                ),
                Err(error) => {
                    log::warn!("Cannot read the rewritten archive metadata for {}: {error}", new_archive_path.display());
                    unrefreshable = true;
                    continue;
                }
            }
        };
        refreshes.push(ArchiveMemberRefresh {
            archive_path: archive.clone(),
            new_archive_path,
            removed_indices: plan.members.iter().map(|member| member.index).collect(),
            new_archive_size: archive_size,
            new_archive_modified_date: modified_date,
        });
    }

    (refreshes, unrefreshable)
}

fn refresh_results(app: &MainWindow, refreshes: &[ArchiveMemberRefresh], shared_models: &Arc<Mutex<SharedModels>>) {
    let rows = {
        let mut shared = shared_models.lock().expect("Shared models poisoned");
        let Some(tool) = shared.shared_images_with_qr_state.as_mut() else {
            return;
        };
        tool.apply_member_removal(refreshes);
        crate::features::images_with_qr::rows_for_tool(tool)
    };

    let model = crate::connect_scan::rows_into_model(rows);
    let mut new_rows = crate::model_operations::clean_groups(ActiveTab::ImagesWithQr, model.iter().collect());

    new_rows = crate::features::images_with_qr::sort::sort_rows_from_state(app, new_rows);

    if app.global::<GuiState>().get_active_tab() != ActiveTab::ImagesWithQr {
        // Another tab owns the grid model right now; only the stored QR rows move.
        let checked = new_rows.iter().filter(|row| row.checked).count();
        app.set_images_with_qr_model(ModelRc::new(VecModel::from(new_rows)));
        crate::connect_row_selection::reset_selection(app, ActiveTab::ImagesWithQr, true);
        crate::connect_row_selection::checker::set_number_of_enabled_items(app, ActiveTab::ImagesWithQr, checked as u64);
        save_session(app, shared_models);
        return;
    }

    let old_rows: Vec<SingleMainListModel> = ActiveTab::ImagesWithQr.get_tool_model(app).iter().collect();
    rows_diff::carry_row_flags(GridTool::ImagesWithQr, &old_rows, &mut new_rows);
    let updates = rows_diff::diff_rows(GridTool::ImagesWithQr, &old_rows, &new_rows);
    log::debug!(
        "qr-refresh: rows {} -> {}, {} row update(s), {} row(s) without an image",
        old_rows.len(),
        new_rows.len(),
        updates.len(),
        rows_diff::missing_image_count(GridTool::ImagesWithQr, &new_rows)
    );

    viewport::capture_removal(app);
    match rows_diff::apply_updates(app, GridTool::ImagesWithQr, &updates) {
        Some(report) => {
            log::debug!("qr-refresh: patched {} removed, {} inserted, {} updated", report.removed, report.inserted, report.updated);
            if grid_enabled(app, ActiveTab::ImagesWithQr) {
                grid::rebuild(app);
            } else {
                viewport::restore(app);
            }
        }
        None => {
            // The result model is not an in-place `VecModel`; replace it and rebuild the tiles.
            log::debug!("qr-refresh: the result model cannot be patched in place, replacing it");
            app.set_images_with_qr_model(ModelRc::new(VecModel::from(new_rows)));
            crate::features::thumbnail_grid::refresh_after_model_change(app);
        }
    }

    crate::connect_row_selection::reset_selection(app, ActiveTab::ImagesWithQr, true);
    let checked = ActiveTab::ImagesWithQr.get_tool_model(app).iter().filter(|row| row.checked).count();
    crate::connect_row_selection::checker::set_number_of_enabled_items(app, ActiveTab::ImagesWithQr, checked as u64);
    app.global::<GuiState>().set_preview_visible(false);

    save_session(app, shared_models);
}

fn save_session(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    let settings = crate::settings::collect_settings(app);
    crate::features::session::save(app, ActiveTab::ImagesWithQr, &settings, shared_models);
}

fn archive_mode_is_active(app: &MainWindow) -> bool {
    app.global::<GuiState>().get_active_tab() == ActiveTab::ImagesWithQr && app.global::<GuiState>().get_images_with_qr_archive_mode()
}

fn checked_archive_members(app: &MainWindow) -> Result<Vec<ArchiveMember>, String> {
    let mut members = Vec::new();
    for row in ActiveTab::ImagesWithQr.get_tool_model(app).iter() {
        if row.header_row || !row.checked {
            continue;
        }
        let Some(member) = archive_member_from_row(&row) else {
            return Err(flk!("rust_archive_removal_stale_row"));
        };
        members.push(member);
    }
    Ok(members)
}

fn archive_member_from_row(row: &SingleMainListModel) -> Option<ArchiveMember> {
    if int_at(row, IntDataImagesWithQr::ArchiveMember) == 0 {
        return None;
    }
    let archive_path = string_at(row, StrDataImagesWithQr::Path);
    let name = string_at(row, StrDataImagesWithQr::Name);
    if archive_path.is_empty() || name.is_empty() {
        return None;
    }
    Some(ArchiveMember {
        archive_path: PathBuf::from(archive_path),
        archive_size: connect_i32_into_u64(
            int_at(row, IntDataImagesWithQr::ArchiveFileSizePart1),
            int_at(row, IntDataImagesWithQr::ArchiveFileSizePart2),
        ),
        archive_modified_date: connect_i32_into_u64(
            int_at(row, IntDataImagesWithQr::ArchiveFileModifiedPart1),
            int_at(row, IntDataImagesWithQr::ArchiveFileModifiedPart2),
        ),
        index: int_at(row, IntDataImagesWithQr::ArchiveIndex) as usize,
        name,
        crc32: int_at(row, IntDataImagesWithQr::ArchiveCrc32) as u32,
        uncompressed_size: connect_i32_into_u64(
            int_at(row, IntDataImagesWithQr::ArchiveUncompressedSizePart1),
            int_at(row, IntDataImagesWithQr::ArchiveUncompressedSizePart2),
        ),
        format: czkawka_core::tools::images_with_qr::archive::ArchiveFormat::Zip,
    })
}

fn int_at(row: &SingleMainListModel, index: IntDataImagesWithQr) -> i32 {
    row.val_int.iter().nth(index as usize).unwrap_or(0)
}

fn string_at(row: &SingleMainListModel, index: StrDataImagesWithQr) -> String {
    row.val_str.iter().nth(index as usize).map(|value| value.to_string()).unwrap_or_default()
}

fn plan_confirmation(plans: &[ArchiveDeletionPlan]) -> String {
    let members: usize = plans.iter().map(|plan| plan.members.len()).sum();
    let freed: u64 = plans.iter().map(|plan| plan.freed_bytes).sum();
    let mut text = flk!(
        "rust_archive_removal_confirmation",
        members = members,
        archives = plans.len(),
        freed = format_size(freed, BINARY)
    );
    let write_bytes: u64 = plans.iter().map(|plan| plan.estimated_write_bytes).sum();
    text.push('\n');
    if write_bytes > 0 {
        text.push_str(&flk!("rust_archive_removal_disk_cost", size = format_size(write_bytes, BINARY)));
    } else {
        text.push_str(&flk!("rust_archive_removal_no_rewrite"));
    }
    text.push('\n');
    text.push_str(&flk!("rust_archive_removal_storage_wear"));
    let conversion_bytes: u64 = plans.iter().filter(|plan| plan.converted_path.is_some()).map(|plan| plan.archive_size).sum();
    if conversion_bytes > czkawka_core::tools::images_with_qr::rewrite::CONVERSION_WARNING_BYTES {
        text.push('\n');
        text.push_str(&flk!("rust_archive_removal_convert_warning", size = format_size(conversion_bytes, BINARY)));
    }
    for plan in plans {
        text.push('\n');
        text.push_str(&flk!(
            "rust_archive_removal_archive_line",
            name = plan.archive_path.file_name().unwrap_or_default().to_string_lossy(),
            members = plan.members.len(),
            freed = format_size(plan.freed_bytes, BINARY),
            remaining = plan.remaining_entries
        ));
        if let Some(target) = &plan.converted_path {
            text.push('\n');
            text.push_str(&flk!(
                "rust_archive_removal_convert_line",
                name = plan.archive_path.file_name().unwrap_or_default().to_string_lossy(),
                target = target.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
    }
    text
}

fn summarize_outcomes(outcomes: &[ArchiveDeletionOutcome]) -> (String, String, bool) {
    let mut members = 0;
    let mut freed = 0_u64;
    let mut archives = 0_usize;
    let mut changed = false;
    let mut details = Vec::new();

    for outcome in outcomes {
        match outcome {
            ArchiveDeletionOutcome::Removed {
                archive,
                members: removed_members,
                freed_bytes,
                backup_left,
            } => {
                changed = true;
                archives += 1;
                members += removed_members;
                freed += freed_bytes;
                details.push(flk!(
                    "rust_archive_removal_removed",
                    path = archive.to_string_lossy(),
                    members = removed_members,
                    freed = format_size(*freed_bytes, BINARY)
                ));
                if let Some(backup) = backup_left {
                    details.push(flk!("rust_archive_removal_backup_left", path = backup.to_string_lossy()));
                }
            }
            ArchiveDeletionOutcome::TrashedWholeArchive {
                archive,
                members: removed_members,
                freed_bytes,
            } => {
                changed = true;
                archives += 1;
                members += removed_members;
                freed += freed_bytes;
                details.push(flk!("rust_archive_removal_trashed_archive", path = archive.to_string_lossy()));
            }
            ArchiveDeletionOutcome::Skipped { archive, reason } => {
                details.push(flk!("rust_archive_removal_skipped", path = archive.to_string_lossy(), reason = reason));
            }
            ArchiveDeletionOutcome::Failed { archive, reason } => {
                details.push(flk!("rust_archive_removal_failed", path = archive.to_string_lossy(), reason = reason));
            }
            ArchiveDeletionOutcome::Cancelled { archive } => {
                details.push(flk!("rust_archive_removal_cancelled", path = archive.to_string_lossy()));
            }
        }
    }

    let summary = flk!("rust_archive_removal_summary", members = members, archives = archives, freed = format_size(freed, BINARY));
    (summary, details.join("\n"), changed)
}

#[cfg(test)]
#[path = "remove_tests.rs"]
mod tests;
