use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crossbeam_channel::Sender;
use fun_time::fun_time;
use humansize::{BINARY, format_size};

use crate::common::image_extensions::SIMILAR_IMAGES_EXTENSIONS;
use crate::common::model::WorkContinueStatus;
use crate::common::progress_data::ProgressData;
use crate::common::tool_data::{CommonData, CommonToolData, DeleteMethod};
use crate::common::traits::{AllTraits, DebugPrint, DeletingItems, PrintResults, Search};
use crate::tools::similar_images_antidupl::{Info, SimilarImagesAntiDupl, SimilarImagesAntiDuplParameters};

impl AllTraits for SimilarImagesAntiDupl {}

impl Search for SimilarImagesAntiDupl {
    #[fun_time(message = "find_similar_images_antidupl", level = "info")]
    fn search(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) {
        let start_time = Instant::now();

        let () = (|| {
            let extensions = SIMILAR_IMAGES_EXTENSIONS;
            if self.prepare_items(Some(extensions)).is_err() {
                return;
            }
            if self.check_files(stop_flag, progress_sender) == WorkContinueStatus::Stop {
                self.common_data.stopped_search = true;
                return;
            }
            if self.scan_images(stop_flag, progress_sender) == WorkContinueStatus::Stop {
                self.common_data.stopped_search = true;
                return;
            }
            if self.find_similar_images(stop_flag, progress_sender) == WorkContinueStatus::Stop {
                self.common_data.stopped_search = true;
                return;
            }
            if self.delete_files(stop_flag, progress_sender) == WorkContinueStatus::Stop {
                self.common_data.stopped_search = true;
            }
        })();

        self.information.scanning_time = start_time.elapsed();

        if !self.common_data.stopped_search {
            self.debug_print();
        }
    }
}

impl DebugPrint for SimilarImagesAntiDupl {
    #[expect(clippy::print_stdout)]
    fn debug_print(&self) {
        if !cfg!(debug_assertions) || cfg!(test) {
            return;
        }

        println!("---------------DEBUG PRINT---------------");
        self.debug_print_common();
        println!("-----------------------------------------");
    }
}

impl PrintResults for SimilarImagesAntiDupl {
    fn write_results<T: Write>(&self, writer: &mut T) -> std::io::Result<()> {
        self.write_base_search_paths(writer)?;
        if self.groups.is_empty() {
            return write!(writer, "Not found any similar images (AntiDupl mode).");
        }

        writeln!(writer, "{} images which have similar friends (AntiDupl mode)\n", self.groups.len())?;
        for group in &self.groups {
            writeln!(writer, "Found {} images which have similar friends", group.len())?;
            for entry in group {
                writeln!(
                    writer,
                    "\"{}\" - {}x{} - {} - difference {:.2}%",
                    entry.path.to_string_lossy(),
                    entry.width,
                    entry.height,
                    format_size(entry.size, BINARY),
                    f64::from(entry.difference) / 1000.0
                )?;
            }
            writeln!(writer)?;
        }
        Ok(())
    }

    fn save_results_to_file_as_json(&self, file_name: &str, pretty_print: bool) -> std::io::Result<()> {
        self.save_results_to_file_as_json_internal(file_name, &self.groups, pretty_print)
    }
}

impl CommonData for SimilarImagesAntiDupl {
    type Info = Info;
    type Parameters = SimilarImagesAntiDuplParameters;

    fn get_information(&self) -> Self::Info {
        self.information
    }

    fn get_params(&self) -> Self::Parameters {
        self.params.clone()
    }

    fn get_cd(&self) -> &CommonToolData {
        &self.common_data
    }

    fn get_cd_mut(&mut self) -> &mut CommonToolData {
        &mut self.common_data
    }

    fn found_any_items(&self) -> bool {
        !self.groups.is_empty()
    }

    fn preserve_nested_included_paths(&self) -> bool {
        !self.path_rules.is_empty()
    }
}

impl DeletingItems for SimilarImagesAntiDupl {
    #[fun_time(message = "delete_files", level = "debug")]
    fn delete_files(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.get_cd().delete_method == DeleteMethod::None {
            return WorkContinueStatus::Continue;
        }
        let files_to_delete = self.groups.clone();
        self.delete_advanced_elements_and_add_to_messages(stop_flag, progress_sender, files_to_delete)
    }
}
