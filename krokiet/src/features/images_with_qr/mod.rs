pub(crate) mod remove;
pub(crate) mod sort;

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::Sender;
use czkawka_core::common::consts::DEFAULT_THREAD_SIZE;
use czkawka_core::common::progress_data::{ImagesWithQrStage, ProgressData, ToolStage};
use czkawka_core::common::tool_data::CommonData;
use czkawka_core::common::traits::{ResultEntry, Search};
use czkawka_core::common::{format_time, split_path};
use czkawka_core::helpers::messages::MessageLimit;
use czkawka_core::tools::images_with_qr::archive::{ArchiveMember, member_extension, read_members};
use czkawka_core::tools::images_with_qr::{ImagesWithQr, QrImageGroup};
use czkawka_core::tools::similar_images::SimilarImagesParameters;
use czkawka_core::tools::similar_images::core::get_string_from_similarity;
use humansize::{BINARY, format_size};
use slint::{ComponentHandle, SharedString, Weak};

use crate::common::{MAX_INT_DATA_IMAGES_WITH_QR, MAX_STR_DATA_IMAGES_WITH_QR, StrDataImagesWithQr, split_u64_into_i32s};
use crate::connect_scan::{PlainRow, ScanData, get_dt_timestamp_string, reset_selection_at_end, rows_into_model, set_common_settings};
use crate::{ActiveTab, GuiState, MainWindow, flk};

pub(crate) fn scan_images_with_qr(app: Weak<MainWindow>, scan_data: ScanData) {
    thread::Builder::new()
        .stack_size(DEFAULT_THREAD_SIZE)
        .spawn(move || {
            let hash_size_text = scan_data.custom_settings.similar_images_sub_hash_size.clone();
            let hash_size: u8 = hash_size_text.parse().unwrap_or_else(|_| {
                log::warn!("Cannot parse hash size \"{hash_size_text}\", using 16");
                16
            });
            let params = SimilarImagesParameters::new(
                scan_data.custom_settings.similar_images_sub_similarity as u32,
                hash_size,
                scan_data.combo_box_items.image_hash_alg.value,
                scan_data.combo_box_items.resize_algorithm.value,
                false,
                false,
                scan_data.combo_box_items.image_geometric_invariance.value,
            );
            let scan_archives = scan_data.custom_settings.images_with_qr_scan_archives;
            let mut tool = ImagesWithQr::new(params);
            tool.set_scan_archives(scan_archives);
            tool.set_grouping_options(scan_data.custom_settings.images_with_qr_grouping_options());
            set_common_settings(&mut tool, &scan_data.custom_settings, &scan_data.stop_flag);

            tool.search(&scan_data.stop_flag, Some(&scan_data.progress_sender));

            if scan_archives {
                extract_archive_previews(&mut tool, Some(&scan_data.progress_sender), &scan_data.stop_flag);
            }
            let info = tool.get_information();
            let stopped_search = tool.get_stopped_search();
            let critical = tool.get_text_messages().critical.clone();
            let messages = tool.get_text_messages().create_messages_text(MessageLimit::NoLimit);
            let rows = rows_for_tool(&tool);
            scan_data.shared_models.lock().expect("Mutex poisoned").shared_images_with_qr_state = Some(tool);
            let session_settings = scan_data.custom_settings.clone();
            let session_shared_models = std::sync::Arc::clone(&scan_data.shared_models);
            let _ = app.upgrade_in_event_loop(move |app| {
                let successful = critical.is_none() && !stopped_search;
                app.global::<GuiState>().set_images_with_qr_archive_mode(scan_archives);
                app.set_images_with_qr_model(rows_into_model(rows));
                if let Some(critical) = critical {
                    app.invoke_scan_ended(critical.into());
                } else {
                    if !stopped_search && scan_data.basic_settings.play_audio_on_scan_completion {
                        scan_data.audio_player.play_scan_completed();
                    }
                    let result_message = flk!(
                        "rust_found_images_with_qr",
                        items_found = info.number_of_qr_images,
                        groups = info.number_of_groups,
                        time = format_time(info.scanning_time)
                    );
                    if !stopped_search && scan_data.basic_settings.show_notification_on_scan_completion {
                        crate::notification_manager::send_scan_completed_notification("Images with QR Codes", &result_message);
                    }
                    app.invoke_scan_ended(result_message.into());
                }
                app.global::<GuiState>().set_info_text(messages.into());
                reset_selection_at_end(&app, ActiveTab::ImagesWithQr);
                if successful {
                    crate::features::session::save(&app, ActiveTab::ImagesWithQr, &session_settings, &session_shared_models);
                }
            });
        })
        .expect("Cannot start thread - not much we can do here");
}

pub(crate) fn rows_for_tool(tool: &ImagesWithQr) -> Vec<PlainRow> {
    rows_for_groups(tool.get_groups().clone(), tool.get_params().hash_size)
}

fn rows_for_groups(groups: Vec<QrImageGroup>, hash_size: u8) -> Vec<PlainRow> {
    let mut rows = Vec::new();
    for group in groups {
        let compared = group.compared;
        rows.push(PlainRow::header_without_reference(header_content(&group)));
        rows.extend(group.files.into_iter().map(|entry| PlainRow::item(file_content(&entry, hash_size, compared))));
    }
    rows
}

fn header_content(group: &QrImageGroup) -> (Vec<SharedString>, Vec<i32>) {
    let payload_set_count = group.payload_set_count();
    let payload_text = if payload_set_count <= 1 {
        summarize_payloads(&group.payloads)
    } else {
        flk!("images_with_qr_multiple_payload_sets", count = payload_set_count)
    };
    let total_size = group.total_size();
    let modified_date = group.files.iter().map(|entry| entry.get_modified_date()).max().unwrap_or(0);
    let size_split = split_u64_into_i32s(total_size);
    let modification_split = split_u64_into_i32s(modified_date);

    let mut strings = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
    strings[StrDataImagesWithQr::Payload as usize] = payload_text.into();
    strings[StrDataImagesWithQr::PayloadCount as usize] = group.payloads.len().to_string().into();
    strings[StrDataImagesWithQr::Size as usize] = format_size(total_size, BINARY).into();
    if modified_date > 0 {
        strings[StrDataImagesWithQr::ModificationDate as usize] = get_dt_timestamp_string(modified_date).into();
    }
    if let Some(scope_path) = group.scope_path.as_deref().or_else(|| group.archive_path()) {
        strings[StrDataImagesWithQr::Path as usize] = scope_path.to_string_lossy().into_owned().into();
        strings[StrDataImagesWithQr::Name as usize] = scope_path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default().into();
    }

    let mut ints = vec![0; MAX_INT_DATA_IMAGES_WITH_QR];
    ints[crate::common::IntDataImagesWithQr::PayloadCount as usize] = group.payloads.len() as i32;
    ints[crate::common::IntDataImagesWithQr::SizePart1 as usize] = size_split.0;
    ints[crate::common::IntDataImagesWithQr::SizePart2 as usize] = size_split.1;
    ints[crate::common::IntDataImagesWithQr::ModificationDatePart1 as usize] = modification_split.0;
    ints[crate::common::IntDataImagesWithQr::ModificationDatePart2 as usize] = modification_split.1;
    (strings, ints)
}

pub(crate) fn extract_archive_previews(tool: &mut ImagesWithQr, progress_sender: Option<&Sender<ProgressData>>, stop_flag: &AtomicBool) {
    let Some(preview_dir) = prepare_preview_directory() else {
        return;
    };
    extract_archive_previews_in(tool.get_groups_mut(), &preview_dir, progress_sender, stop_flag);
}

fn extract_archive_previews_in(groups: &mut [QrImageGroup], preview_dir: &Path, progress_sender: Option<&Sender<ProgressData>>, stop_flag: &AtomicBool) {
    let mut targets: BTreeMap<(PathBuf, usize), PathBuf> = BTreeMap::new();
    let mut by_archive: BTreeMap<PathBuf, Vec<ArchiveMember>> = BTreeMap::new();
    for group in groups.iter() {
        for entry in &group.files {
            let Some(member) = &entry.archive else {
                continue;
            };
            let extension = member_extension(&member.name).unwrap_or_else(|| "img".to_string());
            let mut hasher = DefaultHasher::new();
            member.archive_path.hash(&mut hasher);
            member.index.hash(&mut hasher);
            let target = preview_dir.join(format!("{:016x}.{extension}", hasher.finish()));
            targets.insert((member.archive_path.clone(), member.index), target);
            by_archive.entry(member.archive_path.clone()).or_default().push(member.clone());
        }
    }

    let mut written: BTreeMap<(PathBuf, usize), Result<(), String>> = BTreeMap::new();
    let mut progress = ProgressData::new(ToolStage::ImagesWithQr(ImagesWithQrStage::ExtractingPreviews), by_archive.len(), 0);
    if let Some(sender) = progress_sender {
        let _ = sender.send(progress);
    }
    for (archive_path, members) in by_archive {
        // Extracting reads the archive again, so a stop request ends the run between archives.
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        let mut payloads: BTreeMap<usize, Result<Vec<u8>, String>> = read_members(&archive_path, &members).into_iter().collect();
        for member in members {
            let target = &targets[&(archive_path.clone(), member.index)];
            let result = match payloads.remove(&member.index) {
                Some(Ok(bytes)) => std::fs::write(target, bytes).map_err(|error| format!("Cannot write \"{}\": {error}", target.to_string_lossy())),
                Some(Err(error)) => Err(error),
                None => {
                    log::warn!(
                        "Cannot extract a QR preview from archive \"{}\": member \"{}\" was not decoded",
                        archive_path.to_string_lossy(),
                        member.name
                    );
                    continue;
                }
            };
            written.insert((archive_path.clone(), member.index), result);
        }
        progress.entries_checked += 1;
        if let Some(sender) = progress_sender {
            let _ = sender.send(progress);
        }
    }

    for group in groups {
        for entry in &mut group.files {
            let Some(member) = &entry.archive else {
                continue;
            };
            match written.get(&(member.archive_path.clone(), member.index)) {
                Some(Ok(())) => entry.preview_path = targets.get(&(member.archive_path.clone(), member.index)).cloned(),
                Some(Err(error)) => log::warn!("Cannot extract a QR preview from an archive: {error}"),
                None => {}
            }
        }
    }
}

const PREVIEW_DIR_PREFIX: &str = "czkawka-imgplus-qr-preview-";
const PREVIEW_DIR_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

fn preview_directory() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_millis());
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{PREVIEW_DIR_PREFIX}{}-{stamp}-{sequence}", std::process::id()))
}

#[derive(Default)]
struct PreviewDirectories {
    current: Option<PathBuf>,
    previous: Option<PathBuf>,
}

fn preview_directories() -> &'static Mutex<PreviewDirectories> {
    static DIRECTORIES: OnceLock<Mutex<PreviewDirectories>> = OnceLock::new();
    DIRECTORIES.get_or_init(|| Mutex::new(PreviewDirectories::default()))
}

fn prepare_preview_directory() -> Option<PathBuf> {
    let mut directories = preview_directories().lock().expect("QR preview directory lock poisoned");
    // Keep one older directory alive while the previous results are still shown.
    if let Some(older) = directories.previous.take()
        && let Err(error) = std::fs::remove_dir_all(&older)
    {
        log::debug!("Cannot remove the old QR preview directory: {error}");
    }
    directories.previous = directories.current.take();
    let directory = preview_directory();
    if let Err(error) = std::fs::create_dir_all(&directory) {
        log::error!("Cannot create the QR preview directory \"{}\": {error}", directory.to_string_lossy());
        return None;
    }
    directories.current = Some(directory.clone());
    Some(directory)
}

pub(crate) fn cleanup_preview_directories() {
    let mut directories = preview_directories().lock().expect("QR preview directory lock poisoned");
    for directory in [directories.current.take(), directories.previous.take()].into_iter().flatten() {
        if let Err(error) = std::fs::remove_dir_all(&directory) {
            log::debug!("Cannot remove the QR preview directory: {error}");
        }
    }
}

pub(crate) fn cleanup_stale_preview_directories() {
    cleanup_stale_preview_directories_in(&std::env::temp_dir(), PREVIEW_DIR_MAX_AGE);
}

fn cleanup_stale_preview_directories_in(root: &std::path::Path, older_than: Duration) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREVIEW_DIR_PREFIX) {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let modified = entry.metadata().and_then(|metadata| metadata.modified()).unwrap_or(now);
        if now.duration_since(modified).unwrap_or_default() < older_than {
            continue;
        }
        if let Err(error) = std::fs::remove_dir_all(entry.path()) {
            log::debug!("Cannot remove a stale QR preview directory: {error}");
        }
    }
}

fn file_content(entry: &czkawka_core::tools::images_with_qr::ImagesWithQrEntry, hash_size: u8, compared: bool) -> (Vec<SharedString>, Vec<i32>) {
    let archive_identity = archive_identity_ints(entry);
    let (directory, file) = match &entry.archive {
        Some(member) => (member.archive_path.to_string_lossy().into_owned(), member.name.clone()),
        None => {
            let (directory, file) = split_path(entry.get_path());
            (directory, file)
        }
    };
    let preview_path = match (&entry.preview_path, &entry.archive) {
        (Some(preview), _) => preview.to_string_lossy().into_owned(),
        (None, None) => entry.get_path().to_string_lossy().into_owned(),
        (None, Some(_)) => String::new(),
    };
    let payload_count = entry.payloads.len();
    let modification_split = split_u64_into_i32s(entry.get_modified_date());
    let size_split = split_u64_into_i32s(entry.get_size());
    let similarity = if compared {
        get_string_from_similarity(entry.difference, hash_size)
    } else {
        String::new()
    };

    let strings: [SharedString; MAX_STR_DATA_IMAGES_WITH_QR] = [
        similarity.into(),
        summarize_payloads(&entry.payloads).into(),
        payload_count.to_string().into(),
        format_size(entry.size, BINARY).into(),
        format!("{}x{}", entry.width, entry.height).into(),
        file.into(),
        directory.into(),
        get_dt_timestamp_string(entry.get_modified_date()).into(),
        preview_path.into(),
    ];
    let ints: [i32; MAX_INT_DATA_IMAGES_WITH_QR] = [
        modification_split.0,
        modification_split.1,
        size_split.0,
        size_split.1,
        entry.width as i32,
        entry.height as i32,
        (u64::from(entry.width) * u64::from(entry.height)) as i32,
        entry.difference as i32,
        payload_count as i32,
        archive_identity[0],
        archive_identity[1],
        archive_identity[2],
        archive_identity[3],
        archive_identity[4],
        archive_identity[5],
        archive_identity[6],
        archive_identity[7],
        archive_identity[8],
    ];
    (strings.to_vec(), ints.to_vec())
}

fn archive_identity_ints(entry: &czkawka_core::tools::images_with_qr::ImagesWithQrEntry) -> [i32; 9] {
    let Some(member) = &entry.archive else {
        return [0; 9];
    };
    let uncompressed = split_u64_into_i32s(member.uncompressed_size);
    let archive_size = split_u64_into_i32s(member.archive_size);
    let archive_modified = split_u64_into_i32s(member.archive_modified_date);
    [
        1,
        member.index as i32,
        member.crc32 as i32,
        uncompressed.0,
        uncompressed.1,
        archive_size.0,
        archive_size.1,
        archive_modified.0,
        archive_modified.1,
    ]
}

fn summarize_payloads(payloads: &[String]) -> String {
    let joined = payloads.iter().map(|payload| payload.replace(['\r', '\n'], " ")).collect::<Vec<_>>().join(" | ");
    if joined.chars().count() <= 160 {
        joined
    } else {
        format!("{}...", joined.chars().take(160).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::{QrImageGroup, extract_archive_previews_in, prepare_preview_directory, preview_directory, rows_for_groups, rows_for_tool, summarize_payloads};

    #[test]
    fn the_payload_preview_keeps_multiple_codes_visible() {
        assert_eq!(summarize_payloads(&["a".to_string(), "b".to_string()]), "a | b");
    }

    #[test]
    fn two_scans_get_separate_preview_directories() {
        let first = preview_directory();
        let second = preview_directory();
        assert_ne!(first, second);
        assert!(first.to_string_lossy().contains("czkawka-imgplus-qr-preview"));
    }

    #[test]
    fn the_previous_scan_keeps_its_previews_until_the_next_one_starts() {
        let first = prepare_preview_directory().unwrap();
        std::fs::write(first.join("preview.png"), b"preview").unwrap();
        let second = prepare_preview_directory().unwrap();
        assert!(first.exists());
        let third = prepare_preview_directory().unwrap();
        assert!(!first.exists());
        assert!(second.exists());
        assert_ne!(second, third);

        super::cleanup_preview_directories();
        assert!(!second.exists());
        assert!(!third.exists());
    }

    #[test]
    fn qr_group_headers_are_not_reference_headers() {
        let group = QrImageGroup {
            payloads: vec!["https://example.com".to_string()],
            files: Vec::new(),
            compared: true,
            scope_path: None,
        };
        let model = crate::connect_scan::rows_into_model(rows_for_groups(vec![group], 16));
        let header = model.row_data(0).unwrap();
        assert!(header.header_row);
        assert!(!header.filled_header_row);
    }

    #[test]
    fn a_header_shows_the_archive_name_and_path() {
        use czkawka_core::tools::images_with_qr::ImagesWithQrEntry;
        use czkawka_core::tools::images_with_qr::archive::{ArchiveFormat, ArchiveMember};

        use crate::common::StrDataImagesWithQr;

        let archive_path = std::path::PathBuf::from("books/one.cbz");
        let entry = ImagesWithQrEntry {
            path: archive_path.clone(),
            size: 10,
            width: 10,
            height: 10,
            modified_date: 1_700_000_000,
            payloads: vec!["payload".to_string()],
            hashes: vec![vec![0; 16]],
            difference: 0,
            archive: Some(ArchiveMember {
                archive_path: archive_path.clone(),
                archive_size: 100,
                archive_modified_date: 1_700_000_000,
                index: 0,
                name: "pages/001.png".to_string(),
                crc32: 1,
                uncompressed_size: 10,
                format: ArchiveFormat::Zip,
            }),
            preview_path: None,
        };
        let group = QrImageGroup {
            payloads: vec!["payload".to_string()],
            files: vec![entry],
            compared: false,
            scope_path: Some(archive_path),
        };
        let model = crate::connect_scan::rows_into_model(rows_for_groups(vec![group], 16));
        let header = model.row_data(0).unwrap();

        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::Name as usize).unwrap(), "one.cbz");
        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::Path as usize).unwrap(), "books/one.cbz");
        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::PayloadCount as usize).unwrap(), "1");
        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::Size as usize).unwrap(), "10 B");
    }

    #[test]
    fn a_path_group_header_shows_the_directory() {
        use czkawka_core::tools::images_with_qr::ImagesWithQrEntry;

        use crate::common::StrDataImagesWithQr;

        let entry = ImagesWithQrEntry {
            path: std::path::PathBuf::from("/tmp/photos/a.png"),
            size: 10,
            width: 10,
            height: 10,
            modified_date: 0,
            payloads: vec!["payload".to_string()],
            hashes: Vec::new(),
            difference: 0,
            archive: None,
            preview_path: None,
        };
        let group = QrImageGroup {
            payloads: vec!["payload".to_string()],
            files: vec![entry],
            compared: false,
            scope_path: Some(std::path::PathBuf::from("/tmp/photos")),
        };
        let model = crate::connect_scan::rows_into_model(rows_for_groups(vec![group], 16));
        let header = model.row_data(0).unwrap();

        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::Name as usize).unwrap(), "photos");
        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::Path as usize).unwrap(), "/tmp/photos");
        assert_eq!(header.val_str.row_data(StrDataImagesWithQr::Similarity as usize).unwrap(), "");
    }

    #[test]
    fn qr_headers_without_comparison_leave_similarity_empty() {
        use czkawka_core::tools::images_with_qr::ImagesWithQrEntry;

        use crate::common::StrDataImagesWithQr;

        let entry = ImagesWithQrEntry {
            path: std::path::PathBuf::from("a.png"),
            size: 10,
            width: 10,
            height: 10,
            modified_date: 0,
            payloads: vec!["payload".to_string()],
            hashes: vec![vec![0; 16]],
            difference: 0,
            archive: None,
            preview_path: None,
        };
        let compared = QrImageGroup {
            payloads: vec!["payload".to_string()],
            files: vec![entry.clone()],
            compared: true,
            scope_path: None,
        };
        let not_compared = QrImageGroup {
            payloads: vec!["payload".to_string()],
            files: vec![entry],
            compared: false,
            scope_path: None,
        };

        let compared_model = crate::connect_scan::rows_into_model(rows_for_groups(vec![compared], 16));
        let not_compared_model = crate::connect_scan::rows_into_model(rows_for_groups(vec![not_compared], 16));

        assert!(
            !compared_model
                .row_data(1)
                .unwrap()
                .val_str
                .row_data(StrDataImagesWithQr::Similarity as usize)
                .unwrap()
                .is_empty()
        );
        assert!(
            not_compared_model
                .row_data(1)
                .unwrap()
                .val_str
                .row_data(StrDataImagesWithQr::Similarity as usize)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn stale_preview_directories_are_removed_at_startup() {
        let root = tempfile::tempdir().unwrap();
        let stale = root.path().join("czkawka-imgplus-qr-preview-stale");
        let unrelated = root.path().join("other-cache");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::create_dir_all(&unrelated).unwrap();

        super::cleanup_stale_preview_directories_in(root.path(), std::time::Duration::ZERO);

        assert!(!stale.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn an_archive_scan_keeps_the_preview_of_a_surviving_member_after_removal() {
        use czkawka_core::re_exported::{FilterType, HashAlg};
        use czkawka_core::tools::images_with_qr::archive::{ArchiveFormat, ArchiveMember, entry_metadata};
        use czkawka_core::tools::images_with_qr::{ArchiveMemberRefresh, ImagesWithQr, ImagesWithQrEntry};
        use czkawka_core::tools::similar_images::{GeometricInvariance, SimilarImagesParameters};

        use crate::common::StrDataImagesWithQr;

        let temp = tempfile::tempdir().unwrap();
        let archive_path = temp.path().join("book.cbz");
        write_zip(&archive_path, &[("pages/001.png", b"one"), ("pages/002.png", b"two")]);
        let archive_size = std::fs::metadata(&archive_path).unwrap().len();
        let entry = |member: ArchiveMember| ImagesWithQrEntry {
            path: member.archive_path.clone(),
            size: member.uncompressed_size,
            width: 10,
            height: 10,
            modified_date: 0,
            payloads: vec!["payload".to_string()],
            hashes: vec![vec![0; 16]],
            difference: 0,
            archive: Some(member),
            preview_path: None,
        };

        let params = SimilarImagesParameters::new(0, 16, HashAlg::Mean, FilterType::Lanczos3, false, false, GeometricInvariance::Off);
        let mut tool = ImagesWithQr::new(params);
        tool.get_groups_mut().push(QrImageGroup {
            payloads: vec!["payload".to_string()],
            files: entry_metadata(&archive_path, ArchiveFormat::Zip)
                .unwrap()
                .into_iter()
                .map(|meta| ArchiveMember {
                    archive_path: archive_path.clone(),
                    archive_size,
                    archive_modified_date: 0,
                    index: meta.index,
                    name: meta.name,
                    crc32: meta.crc32.unwrap(),
                    uncompressed_size: meta.size,
                    format: ArchiveFormat::Zip,
                })
                .map(entry)
                .collect(),
            compared: false,
            scope_path: Some(archive_path.clone()),
        });

        extract_archive_previews_in(tool.get_groups_mut(), temp.path(), None, &std::sync::atomic::AtomicBool::new(false));
        tool.apply_member_removal(&[ArchiveMemberRefresh {
            archive_path: archive_path.clone(),
            new_archive_path: archive_path,
            removed_indices: [0].into(),
            new_archive_size: archive_size,
            new_archive_modified_date: 0,
        }]);

        let model = crate::connect_scan::rows_into_model(rows_for_tool(&tool));
        assert_eq!(model.row_count(), 2, "one header and the surviving page");
        let surviving = model.row_data(1).unwrap();
        let preview = surviving.val_str.row_data(StrDataImagesWithQr::PreviewPath as usize).unwrap();
        assert!(!preview.is_empty(), "the surviving row must keep its preview identity");
        assert!(std::path::Path::new(preview.as_str()).exists());
    }

    #[test]
    fn a_stopped_preview_extraction_writes_nothing() {
        use czkawka_core::tools::images_with_qr::ImagesWithQrEntry;
        use czkawka_core::tools::images_with_qr::archive::{ArchiveFormat, ArchiveMember, entry_metadata};

        let temp = tempfile::tempdir().unwrap();
        let archive_path = temp.path().join("book.cbz");
        write_zip(&archive_path, &[("pages/001.png", b"one")]);
        let archive_size = std::fs::metadata(&archive_path).unwrap().len();
        let member = entry_metadata(&archive_path, ArchiveFormat::Zip).unwrap().remove(0);
        let entry = ImagesWithQrEntry {
            path: archive_path.clone(),
            size: member.size,
            width: 10,
            height: 10,
            modified_date: 0,
            payloads: vec!["payload".to_string()],
            hashes: vec![vec![0; 16]],
            difference: 0,
            archive: Some(ArchiveMember {
                archive_path: archive_path.clone(),
                archive_size,
                archive_modified_date: 0,
                index: member.index,
                name: member.name,
                crc32: member.crc32.unwrap(),
                uncompressed_size: member.size,
                format: ArchiveFormat::Zip,
            }),
            preview_path: None,
        };
        let mut groups = vec![QrImageGroup {
            payloads: vec!["payload".to_string()],
            files: vec![entry],
            compared: false,
            scope_path: Some(archive_path),
        }];
        let preview_dir = temp.path().join("previews");
        std::fs::create_dir(&preview_dir).unwrap();

        extract_archive_previews_in(&mut groups, &preview_dir, None, &std::sync::atomic::AtomicBool::new(true));

        assert_eq!(std::fs::read_dir(&preview_dir).unwrap().count(), 0);
        assert!(groups[0].files.iter().all(|entry| entry.preview_path.is_none()));
    }

    fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;

        let file = std::fs::File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }
}
