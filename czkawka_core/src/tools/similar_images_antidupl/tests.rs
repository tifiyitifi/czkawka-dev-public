use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::{GrayImage, Luma};

use crate::common::tool_data::CommonData;
use crate::common::traits::Search;
use crate::tools::similar_images::GeometricInvariance;
use crate::tools::similar_images_antidupl::signature::compute_fast;
use crate::tools::similar_images_antidupl::{
    AntiDuplFolderRule, AntiDuplGroupScope, AntiDuplPathGroup, AntiDuplPathRule, SimilarImagesAntiDupl, SimilarImagesAntiDuplEntry, SimilarImagesAntiDuplParameters,
};

fn params(threshold: f64, invariance: GeometricInvariance) -> SimilarImagesAntiDuplParameters {
    SimilarImagesAntiDuplParameters::new(threshold, 32, invariance, true, false, false, image::imageops::FilterType::Triangle)
}

fn entry(name: &str, pixels: Vec<u8>) -> SimilarImagesAntiDuplEntry {
    SimilarImagesAntiDuplEntry {
        path: PathBuf::from(name),
        size: 100,
        width: 64,
        height: 64,
        modified_date: 0,
        side: 32,
        fast: compute_fast(&pixels, 32),
        pixels,
        pixel_hash: name.len() as u64,
        blockiness: None,
        blurring: None,
        difference: 0,
    }
}

fn entry_with_size(name: &str, pixels: Vec<u8>, width: u32, height: u32) -> SimilarImagesAntiDuplEntry {
    SimilarImagesAntiDuplEntry {
        width,
        height,
        ..entry(name, pixels)
    }
}

fn solid(value: u8) -> Vec<u8> {
    vec![value; 32 * 32]
}

fn gradient() -> Vec<u8> {
    let mut image = GrayImage::new(32, 32);
    for y in 0..32 {
        for x in 0..32 {
            image.put_pixel(x, y, Luma([(x * 8 + y * 3) as u8]));
        }
    }
    image.into_raw()
}

fn find(tool: &mut SimilarImagesAntiDupl) {
    let result = tool.find_similar_images(&Arc::default(), None);
    assert!(matches!(result, crate::common::model::WorkContinueStatus::Continue));
}

#[test]
fn identical_images_form_one_group() {
    let pixels = solid(120);
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.entries.insert("a".into(), entry("a", pixels.clone()));
    tool.entries.insert("b".into(), entry("b", pixels));
    find(&mut tool);

    assert_eq!(tool.groups.len(), 1);
    assert_eq!(tool.groups[0].len(), 2);
    assert_eq!(tool.groups[0][0].difference, 0);
}

#[test]
fn different_solid_images_do_not_match() {
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.entries.insert("a".into(), entry("a", solid(10)));
    tool.entries.insert("b".into(), entry("b", solid(240)));
    find(&mut tool);

    assert!(tool.groups.is_empty());
}

#[test]
fn full_scan_finds_copied_image() {
    let dir = tempfile::tempdir().unwrap();
    let source = std::path::Path::new("test_resources/images/normal.jpg");
    std::fs::copy(source, dir.path().join("first.jpg")).unwrap();
    std::fs::copy(source, dir.path().join("second.jpg")).unwrap();

    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.set_included_paths(vec![dir.path().to_path_buf()]);
    tool.set_use_cache(false);
    tool.search(&Arc::default(), None);

    assert_eq!(tool.get_groups().len(), 1);
    assert_eq!(tool.get_groups()[0].len(), 2);
    assert_eq!(tool.get_information().number_of_duplicates, 1);
    assert!(tool.get_groups()[0][0].blockiness.is_some());
    assert!(tool.get_groups()[0][0].blurring.is_some());
}

#[test]
fn removing_and_restoring_group_entries_keeps_the_group() {
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.groups = vec![vec![entry("a", solid(10)), entry("b", solid(20)), entry("c", solid(30))]];

    let removed = tool.remove_paths(&[PathBuf::from("b")]);
    assert_eq!(removed.len(), 1);
    assert_eq!(tool.groups[0].len(), 2);

    tool.restore_groups(removed);
    assert_eq!(tool.groups.len(), 1);
    assert_eq!(tool.groups[0].len(), 3);
    assert!(tool.groups[0].iter().any(|entry| entry.path == Path::new("b")));
}

#[test]
fn rotated_images_match_only_with_rotation_enabled() {
    let image = GrayImage::from_raw(32, 32, gradient()).unwrap();
    let rotated = image::imageops::rotate90(&image).into_raw();

    let mut without_rotation = SimilarImagesAntiDupl::new(params(2.0, GeometricInvariance::Off));
    without_rotation.entries.insert("a".into(), entry("a", image.clone().into_raw()));
    without_rotation.entries.insert("b".into(), entry("b", rotated.clone()));
    find(&mut without_rotation);
    assert!(without_rotation.groups.is_empty());

    let mut with_rotation = SimilarImagesAntiDupl::new(params(2.0, GeometricInvariance::MirrorFlipRotate90));
    with_rotation.entries.insert("a".into(), entry("a", image.into_raw()));
    with_rotation.entries.insert("b".into(), entry("b", rotated));
    find(&mut with_rotation);
    assert_eq!(with_rotation.groups.len(), 1);
}

#[test]
fn a_rotated_non_square_image_matches_with_rotation_enabled() {
    let image = GrayImage::from_raw(32, 32, gradient()).unwrap();
    let rotated = image::imageops::rotate90(&image).into_raw();

    let mut without_rotation = SimilarImagesAntiDupl::new(params(2.0, GeometricInvariance::Off));
    without_rotation.entries.insert("a".into(), entry_with_size("a", image.clone().into_raw(), 64, 48));
    without_rotation.entries.insert("b".into(), entry_with_size("b", rotated.clone(), 48, 64));
    find(&mut without_rotation);
    assert!(without_rotation.groups.is_empty());

    let mut with_rotation = SimilarImagesAntiDupl::new(params(2.0, GeometricInvariance::MirrorFlipRotate90));
    with_rotation.entries.insert("a".into(), entry_with_size("a", image.into_raw(), 64, 48));
    with_rotation.entries.insert("b".into(), entry_with_size("b", rotated, 48, 64));
    find(&mut with_rotation);
    assert_eq!(with_rotation.groups.len(), 1);
}

fn path_rule(path: &str, group: Option<u32>, folder_rule: AntiDuplFolderRule, recursive: bool) -> AntiDuplPathRule {
    AntiDuplPathRule {
        path: PathBuf::from(path),
        group,
        folder_rule,
        recursive,
    }
}

fn group(id: u32, scope: AntiDuplGroupScope) -> AntiDuplPathGroup {
    AntiDuplPathGroup { id, scope }
}

#[test]
fn an_intra_only_group_never_matches_an_unrelated_path() {
    let pixels = solid(120);
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.entries.insert("a1".into(), entry("root/a1.jpg", pixels.clone()));
    tool.entries.insert("a2".into(), entry("root/a2.jpg", pixels.clone()));
    tool.entries.insert("b1".into(), entry("other/b1.jpg", pixels));
    tool.set_path_config(&[group(1, AntiDuplGroupScope::IntraOnly)], &[path_rule("root", Some(1), AntiDuplFolderRule::Any, true)]);
    find(&mut tool);

    assert_eq!(tool.groups.len(), 1);
    assert_eq!(tool.groups[0].len(), 2);
    assert!(
        tool.groups[0]
            .iter()
            .all(|entry| entry.path == Path::new("root/a1.jpg") || entry.path == Path::new("root/a2.jpg"))
    );
}

#[test]
fn an_inter_only_group_skips_its_own_pairs() {
    let pixels = solid(120);
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.entries.insert("b1".into(), entry("root/lib/one/b1.jpg", pixels.clone()));
    tool.entries.insert("b2".into(), entry("root/lib/two/b2.jpg", pixels.clone()));
    tool.set_path_config(&[group(1, AntiDuplGroupScope::InterOnly)], &[path_rule("root/lib", Some(1), AntiDuplFolderRule::Any, true)]);
    find(&mut tool);
    assert!(tool.groups.is_empty(), "an inter-only group compares only with the outside");

    let mut with_outside = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    with_outside.entries.insert("b1".into(), entry("root/lib/one/b1.jpg", pixels.clone()));
    with_outside.entries.insert("b2".into(), entry("root/lib/two/b2.jpg", pixels.clone()));
    with_outside.entries.insert("c1".into(), entry("root/other/c1.jpg", pixels));
    with_outside.set_path_config(&[group(1, AntiDuplGroupScope::InterOnly)], &[path_rule("root/lib", Some(1), AntiDuplFolderRule::Any, true)]);
    find(&mut with_outside);
    assert_eq!(with_outside.groups.len(), 1);
    assert_eq!(with_outside.groups[0].len(), 3);
}

#[test]
fn same_folder_only_keeps_pairs_of_one_folder() {
    let pixels = solid(120);
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.entries.insert("x".into(), entry("root/a/x.jpg", pixels.clone()));
    tool.entries.insert("y".into(), entry("root/a/y.jpg", pixels.clone()));
    tool.entries.insert("z".into(), entry("root/b/z.jpg", pixels));
    tool.set_path_config(&[], &[path_rule("root", None, AntiDuplFolderRule::SameFolderOnly, true)]);
    find(&mut tool);

    assert_eq!(tool.groups.len(), 1);
    assert_eq!(tool.groups[0].len(), 2);
    assert!(tool.groups[0].iter().all(|entry| entry.path != Path::new("root/b/z.jpg")));
}

#[test]
fn no_same_folder_skips_pairs_of_one_folder() {
    let pixels = solid(120);
    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.entries.insert("x".into(), entry("root/a/x.jpg", pixels.clone()));
    tool.entries.insert("y".into(), entry("root/a/y.jpg", pixels));
    tool.set_path_config(&[], &[path_rule("root", None, AntiDuplFolderRule::NoSameFolder, true)]);
    find(&mut tool);

    assert!(tool.groups.is_empty(), "two files of one folder are not compared");
}

#[test]
fn a_non_recursive_root_skips_subfolders() {
    let dir = tempfile::tempdir().unwrap();
    let recursive_root = dir.path().join("rec");
    let flat_root = dir.path().join("flat");
    std::fs::create_dir_all(recursive_root.join("sub")).unwrap();
    std::fs::create_dir_all(flat_root.join("sub")).unwrap();
    let source = std::path::Path::new("test_resources/images/normal.jpg");
    std::fs::copy(source, recursive_root.join("a.jpg")).unwrap();
    std::fs::copy(source, recursive_root.join("sub/b.jpg")).unwrap();
    std::fs::copy(source, flat_root.join("c.jpg")).unwrap();
    std::fs::copy(source, flat_root.join("sub/d.jpg")).unwrap();

    let mut tool = SimilarImagesAntiDupl::new(params(5.0, GeometricInvariance::Off));
    tool.set_included_paths(vec![recursive_root.clone(), flat_root.clone()]);
    tool.set_path_config(
        &[],
        &[
            path_rule(&recursive_root.to_string_lossy(), None, AntiDuplFolderRule::Any, true),
            path_rule(&flat_root.to_string_lossy(), None, AntiDuplFolderRule::Any, false),
        ],
    );
    tool.set_use_cache(false);
    tool.search(&Arc::default(), None);

    assert_eq!(tool.get_information().initial_found_files, 3);
    assert_eq!(tool.get_groups().len(), 1);
    assert_eq!(tool.get_groups()[0].len(), 3);
}
