use std::sync::{Arc, Mutex};

use czkawka_core::common::tool_data::CommonData;
use czkawka_core::common::traits::PrintResults;
use czkawka_core::tools::bad_extensions::BadExtensions;
use czkawka_core::tools::bad_names::BadNames;
use czkawka_core::tools::big_file::BigFile;
use czkawka_core::tools::broken_files::BrokenFiles;
use czkawka_core::tools::disk_usage::DiskUsage;
use czkawka_core::tools::duplicate::DuplicateFinder;
use czkawka_core::tools::empty_files::EmptyFiles;
use czkawka_core::tools::empty_folder::EmptyFolder;
use czkawka_core::tools::exif_remover::ExifRemover;
// fork: images-with-qr
use czkawka_core::tools::images_with_qr::ImagesWithQr;
use czkawka_core::tools::invalid_symlinks::InvalidSymlinks;
use czkawka_core::tools::same_music::SameMusic;
use czkawka_core::tools::similar_images::SimilarImages;
// fork: similar-images-antidupl
use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDupl;
use czkawka_core::tools::similar_videos::SimilarVideos;
use czkawka_core::tools::temporary::Temporary;
use czkawka_core::tools::video_optimizer::VideoOptimizer;

use crate::ActiveTab;

pub(crate) fn save_base_file_name(active_tab: ActiveTab) -> &'static str {
    match active_tab {
        ActiveTab::DuplicateFiles => "results_duplicates",
        ActiveTab::EmptyFolders => "results_empty_directories",
        ActiveTab::EmptyFiles => "results_empty_files",
        ActiveTab::TemporaryFiles => "results_temporary_files",
        ActiveTab::BigFiles => "results_big_files",
        ActiveTab::SimilarImages => "results_similar_images",
        ActiveTab::SimilarImagesAntiDupl => "results_similar_images_antidupl",
        ActiveTab::ImagesWithQr => "results_images_with_qr",
        ActiveTab::SimilarVideos => "results_similar_videos",
        ActiveTab::SimilarMusic => "results_same_music",
        ActiveTab::InvalidSymlinks => "results_invalid_symlinks",
        ActiveTab::BrokenFiles => "results_broken_files",
        ActiveTab::BadExtensions => "results_bad_extensions",
        ActiveTab::BadNames => "results_bad_names",
        ActiveTab::ExifRemover => "results_exif_remover",
        ActiveTab::VideoOptimizer => "results_video_optimizer",
        ActiveTab::DiskUsage => "results_disk_usage",
        ActiveTab::Settings | ActiveTab::About => "",
    }
}

pub struct SharedModels {
    pub shared_duplication_state: Option<DuplicateFinder>,
    pub shared_empty_folders_state: Option<EmptyFolder>,
    pub shared_empty_files_state: Option<EmptyFiles>,
    pub shared_temporary_files_state: Option<Temporary>,
    pub shared_big_files_state: Option<BigFile>,
    pub shared_similar_images_state: Option<SimilarImages>,
    // fork: similar-images-antidupl
    pub shared_similar_images_antidupl_state: Option<SimilarImagesAntiDupl>,
    // fork: images-with-qr
    pub shared_images_with_qr_state: Option<ImagesWithQr>,
    pub shared_similar_videos_state: Option<SimilarVideos>,
    pub shared_same_music_state: Option<SameMusic>,
    pub shared_same_invalid_symlinks: Option<InvalidSymlinks>,
    pub shared_broken_files_state: Option<BrokenFiles>,
    pub shared_bad_extensions_state: Option<BadExtensions>,
    pub shared_bad_names_state: Option<BadNames>,
    pub shared_exif_remover_state: Option<ExifRemover>,
    pub shared_video_optimizer_state: Option<VideoOptimizer>,
    pub shared_disk_usage_state: Option<DiskUsage>,
}

impl SharedModels {
    pub fn new() -> Self {
        Self {
            shared_duplication_state: None,
            shared_empty_folders_state: None,
            shared_empty_files_state: None,
            shared_temporary_files_state: None,
            shared_big_files_state: None,
            shared_similar_images_state: None,
            shared_similar_images_antidupl_state: None,
            shared_images_with_qr_state: None,
            shared_similar_videos_state: None,
            shared_same_music_state: None,
            shared_same_invalid_symlinks: None,
            shared_broken_files_state: None,
            shared_bad_extensions_state: None,
            shared_bad_names_state: None,
            shared_exif_remover_state: None,
            shared_video_optimizer_state: None,
            shared_disk_usage_state: None,
        }
    }

    pub fn new_shared() -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self::new()))
    }

    pub(crate) fn save_results(&self, active_tab: ActiveTab, chosen_dir: &str) -> Result<(), String> {
        let cd = chosen_dir;
        let base = save_base_file_name(active_tab);
        let result = match active_tab {
            ActiveTab::DuplicateFiles => self.shared_duplication_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::EmptyFolders => self.shared_empty_folders_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::EmptyFiles => self.shared_empty_files_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::TemporaryFiles => self.shared_temporary_files_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::BigFiles => self.shared_big_files_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::SimilarImages => self.shared_similar_images_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::SimilarImagesAntiDupl => self.shared_similar_images_antidupl_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::ImagesWithQr => self.shared_images_with_qr_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::SimilarVideos => self.shared_similar_videos_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::SimilarMusic => self.shared_same_music_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::InvalidSymlinks => self.shared_same_invalid_symlinks.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::BrokenFiles => self.shared_broken_files_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::BadExtensions => self.shared_bad_extensions_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::BadNames => self.shared_bad_names_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::ExifRemover => self.shared_exif_remover_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::VideoOptimizer => self.shared_video_optimizer_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::DiskUsage => self.shared_disk_usage_state.as_ref().map(|x| x.save_all_in_one(cd, base)),
            ActiveTab::Settings | ActiveTab::About => panic!("Cannot save results for settings or about tab"),
        };

        match result.expect("Tried to save results, without running scan(bug which needs to be fixed)") {
            Ok(()) => Ok(()),
            Err(e) => Err(format!("Failed to save results to folder \"{cd}\", reason {e}")),
        }
    }

    pub(crate) fn get_use_reference_folders(&self, active_tab: ActiveTab) -> bool {
        let used_reference_folder = match active_tab {
            ActiveTab::DuplicateFiles => self.shared_duplication_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::EmptyFolders => self.shared_empty_folders_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::EmptyFiles => self.shared_empty_files_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::TemporaryFiles => self.shared_temporary_files_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::BigFiles => self.shared_big_files_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::SimilarImages => self.shared_similar_images_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::SimilarImagesAntiDupl => self.shared_similar_images_antidupl_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::ImagesWithQr => self.shared_images_with_qr_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::SimilarVideos => self.shared_similar_videos_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::SimilarMusic => self.shared_same_music_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::InvalidSymlinks => self.shared_same_invalid_symlinks.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::BrokenFiles => self.shared_broken_files_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::BadExtensions => self.shared_bad_extensions_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::BadNames => self.shared_bad_names_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::ExifRemover => self.shared_exif_remover_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::VideoOptimizer => self.shared_video_optimizer_state.as_ref().map(|e| e.get_use_reference_folders()),
            ActiveTab::DiskUsage => None,
            ActiveTab::Settings | ActiveTab::About => panic!("Cannot get use reference folders for settings or about tab"),
        }
        .unwrap_or(false);

        let tab_can_use_reference_folders = active_tab.get_is_header_mode();

        tab_can_use_reference_folders && used_reference_folder
    }
}
