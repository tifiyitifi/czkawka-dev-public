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
use crate::tools::images_with_qr::{ImagesWithQr, Info};
use crate::tools::similar_images::SimilarImagesParameters;

impl AllTraits for ImagesWithQr {}

impl Search for ImagesWithQr {
    #[fun_time(message = "find_images_with_qr", level = "info")]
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
            if self.decode_and_hash(stop_flag, progress_sender) == WorkContinueStatus::Stop {
                self.common_data.stopped_search = true;
                return;
            }
            if self.group_images(stop_flag, progress_sender) == WorkContinueStatus::Stop {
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

impl DebugPrint for ImagesWithQr {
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

impl PrintResults for ImagesWithQr {
    fn write_results<T: Write>(&self, writer: &mut T) -> std::io::Result<()> {
        self.write_base_search_paths(writer)?;
        if self.groups.is_empty() {
            return write!(writer, "Not found any images with QR codes.");
        }

        writeln!(writer, "{} QR image groups\n", self.groups.len())?;
        for group in &self.groups {
            writeln!(writer, "QR content: {}", group.payloads.join(" | "))?;
            for entry in &group.files {
                let source = match &entry.archive {
                    Some(member) => format!("{} > {}", member.archive_path.to_string_lossy(), member.name),
                    None => entry.path.to_string_lossy().into_owned(),
                };
                writeln!(
                    writer,
                    "\"{}\" - {}x{} - {} - difference {}",
                    source,
                    entry.width,
                    entry.height,
                    format_size(entry.size, BINARY),
                    entry.difference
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

impl CommonData for ImagesWithQr {
    type Info = Info;
    type Parameters = SimilarImagesParameters;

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
}

impl DeletingItems for ImagesWithQr {
    #[fun_time(message = "delete_files", level = "debug")]
    fn delete_files(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.get_scan_archives() {
            // Archive members are read only in this slice; removing them needs a planned rewrite.
            return WorkContinueStatus::Continue;
        }
        if self.get_cd().delete_method == DeleteMethod::None {
            return WorkContinueStatus::Continue;
        }
        let files_to_delete = self.groups.iter().map(|group| group.files.clone()).collect();
        self.delete_advanced_elements_and_add_to_messages(stop_flag, progress_sender, files_to_delete)
    }
}
