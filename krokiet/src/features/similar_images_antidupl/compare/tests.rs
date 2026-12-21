use super::details::{Quality, Reason, Recommendation, build_pairs, format_difference, parse_difference_bp, quality_flags, recommend, resolve_pixels};
use super::{ImageInfo, step_target};

fn image(name: &str, difference_bp: u32) -> ImageInfo {
    ImageInfo {
        path: std::path::PathBuf::from(name),
        name: name.to_string(),
        dir: "images".to_string(),
        resolution: "100x100".to_string(),
        size: "10 KB".to_string(),
        difference_bp,
        pixels: 10_000,
        size_bytes: 10_000,
        modified_date: 0,
        blockiness: None,
        blurring: None,
    }
}

fn sized(name: &str, resolution: &str, size_bytes: u64) -> ImageInfo {
    ImageInfo {
        path: std::path::PathBuf::from(name),
        name: name.to_string(),
        dir: "images".to_string(),
        resolution: resolution.to_string(),
        size: "10 KB".to_string(),
        difference_bp: 0,
        pixels: resolve_pixels(resolution),
        size_bytes,
        modified_date: 0,
        blockiness: None,
        blurring: None,
    }
}

#[test]
fn a_group_of_two_has_one_pair() {
    let pairs = build_pairs(&[image("first.jpg", 10), image("second.jpg", 25)]);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].pair, 1);
    assert_eq!((pairs[0].left, pairs[0].right), (0, 1));
    assert_eq!(pairs[0].difference_bp, 25);
}

#[test]
fn a_group_of_three_has_three_pairs_sorted_by_difference() {
    let pairs = build_pairs(&[image("a.jpg", 5), image("b.jpg", 40), image("c.jpg", 20)]);
    assert_eq!(pairs.len(), 3);
    assert_eq!(
        pairs.iter().map(|pair| (pair.left, pair.right, pair.difference_bp)).collect::<Vec<_>>(),
        vec![(0, 2, 20), (0, 1, 40), (1, 2, 40)]
    );
}

#[test]
fn a_group_of_four_has_six_pairs() {
    let images: Vec<ImageInfo> = (0..4).map(|index| image(&format!("{index}.jpg"), index as u32)).collect();
    assert_eq!(build_pairs(&images).len(), 6);
}

#[test]
fn the_less_similar_entry_sets_the_pair_difference() {
    let pairs = build_pairs(&[image("a.jpg", 1), image("b.jpg", 30)]);
    assert_eq!(pairs[0].difference_bp, 30);
}

#[test]
fn a_difference_string_round_trips() {
    assert_eq!(parse_difference_bp("0.02%"), 20);
    assert_eq!(parse_difference_bp("12.47%"), 12470);
    assert_eq!(format_difference(20), "0.02%");
}

#[test]
fn pair_step_clamps_to_the_pair_list() {
    assert_eq!(step_target(4, 10, 1), Some(5));
    assert_eq!(step_target(4, 10, -1), Some(3));
    assert_eq!(step_target(9, 10, 1), Some(9));
    assert_eq!(step_target(0, 10, -1), Some(0));
    assert_eq!(step_target(-1, 10, 1), Some(0));
    assert_eq!(step_target(-1, 10, -1), Some(9));
    assert_eq!(step_target(4, 10, 100_000), Some(9));
    assert_eq!(step_target(4, 10, -100_000), Some(0));
    assert_eq!(step_target(4, 0, 1), None);
}

#[test]
fn group_step_clamps_to_the_group_list() {
    assert_eq!(step_target(10, 748, 1), Some(11));
    assert_eq!(step_target(10, 748, -10), Some(0));
    assert_eq!(step_target(747, 748, 100_000), Some(747));
    assert_eq!(step_target(-1, 748, 0), Some(0));
}

#[test]
fn resolution_pixels_parse_both_separators() {
    assert_eq!(resolve_pixels("1920x1080"), 2_073_600);
    assert_eq!(resolve_pixels("1920 X 1080"), 2_073_600);
    assert_eq!(resolve_pixels("640x480"), 307_200);
    assert_eq!(resolve_pixels("unknown"), 0);
}

#[test]
fn identical_pixels_keep_the_larger_file() {
    let mut left = sized("left.jpg", "800x600", 5_000);
    let mut right = sized("right.jpg", "800x600", 1_000);
    left.modified_date = 10;
    right.modified_date = 20;
    assert_eq!(recommend(&left, &right, 0), Recommendation::KeepLeft(Reason::LargerFile));
    assert_eq!(recommend(&right, &left, 0), Recommendation::KeepRight(Reason::LargerFile));
}

#[test]
fn a_larger_and_sharper_image_is_recommended() {
    let mut left = sized("left.jpg", "1600x1200", 5_000);
    left.blockiness = Some(2.0);
    let mut right = sized("right.jpg", "800x600", 1_000);
    right.blockiness = Some(6.0);
    assert_eq!(recommend(&left, &right, 100), Recommendation::KeepLeft(Reason::LargerFile));
    assert_eq!(recommend(&right, &left, 100), Recommendation::KeepRight(Reason::LargerFile));
}

#[test]
fn conflicting_metrics_give_no_recommendation() {
    let mut left = sized("left.jpg", "1600x1200", 1_000);
    left.blockiness = Some(9.0);
    let mut right = sized("right.jpg", "800x600", 5_000);
    right.blockiness = Some(1.0);
    assert_eq!(recommend(&left, &right, 100), Recommendation::None);
}

#[test]
fn quality_flags_mark_the_larger_file_and_resolution() {
    let small = sized("small.jpg", "800x600", 500);
    let large = sized("large.jpg", "1600x1200", 5_000);
    let quality = quality_flags(&small, &large);
    assert_eq!(
        quality,
        Quality {
            left_res_better: false,
            left_size_better: false,
            right_res_better: true,
            right_size_better: true,
        }
    );

    let equal = quality_flags(&small, &small);
    assert_eq!(equal, Quality::default());
}
