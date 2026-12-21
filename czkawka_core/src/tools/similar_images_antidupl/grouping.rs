use std::collections::{BTreeSet, HashMap};

use crate::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;

pub struct DisjointSet {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl DisjointSet {
    pub fn new(size: usize) -> Self {
        Self {
            parent: (0..size).collect(),
            rank: vec![0; size],
        }
    }

    pub fn find(&mut self, mut value: usize) -> usize {
        while self.parent[value] != value {
            self.parent[value] = self.parent[self.parent[value]];
            value = self.parent[value];
        }
        value
    }

    pub fn union(&mut self, first: usize, second: usize) {
        let first_root = self.find(first);
        let second_root = self.find(second);
        if first_root == second_root {
            return;
        }

        match self.rank[first_root].cmp(&self.rank[second_root]) {
            std::cmp::Ordering::Less => self.parent[first_root] = second_root,
            std::cmp::Ordering::Greater => self.parent[second_root] = first_root,
            std::cmp::Ordering::Equal => {
                self.parent[second_root] = first_root;
                self.rank[first_root] = self.rank[first_root].saturating_add(1);
            }
        }
    }
}

pub fn collect_groups(entries: &[SimilarImagesAntiDuplEntry], mut dsu: DisjointSet, best_difference: &[f64]) -> Vec<Vec<SimilarImagesAntiDuplEntry>> {
    let mut grouped: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..entries.len() {
        let root = dsu.find(index);
        grouped.entry(root).or_default().push(index);
    }

    let mut groups: Vec<Vec<SimilarImagesAntiDuplEntry>> = grouped
        .into_values()
        .filter(|indices| indices.len() >= 2)
        .map(|indices| {
            let mut group: Vec<SimilarImagesAntiDuplEntry> = indices
                .into_iter()
                .map(|index| {
                    let mut entry = entries[index].clone();
                    entry.difference = to_basis_points(best_difference[index]);
                    entry
                })
                .collect();
            group.sort_by_key(|entry| (entry.difference, u64::MAX - entry.size));
            group
        })
        .collect();

    groups.sort_by(|left, right| {
        let left_size = left.iter().map(|entry| entry.size).sum::<u64>();
        let right_size = right.iter().map(|entry| entry.size).sum::<u64>();
        right_size.cmp(&left_size).then_with(|| {
            let left_path = left.iter().map(|entry| entry.path.as_path()).min();
            let right_path = right.iter().map(|entry| entry.path.as_path()).min();
            left_path.cmp(&right_path)
        })
    });
    groups
}

pub fn to_basis_points(difference: f64) -> u32 {
    if difference <= 0.0 { 0 } else { ((difference * 1000.0).round() as u32).max(1) }
}

pub fn exclude_items_with_same_size(groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) -> Vec<Vec<SimilarImagesAntiDuplEntry>> {
    groups
        .into_iter()
        .filter_map(|group| {
            let mut sizes = BTreeSet::new();
            let kept: Vec<_> = group.into_iter().filter(|entry| sizes.insert(entry.size)).collect();
            (kept.len() > 1).then_some(kept)
        })
        .collect()
}

pub fn exclude_items_with_same_resolution(groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) -> Vec<Vec<SimilarImagesAntiDuplEntry>> {
    groups
        .into_iter()
        .filter_map(|group| {
            let mut resolutions = BTreeSet::new();
            let kept: Vec<_> = group.into_iter().filter(|entry| resolutions.insert((entry.width, entry.height))).collect();
            (kept.len() > 1).then_some(kept)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{DisjointSet, collect_groups, exclude_items_with_same_size, to_basis_points};
    use crate::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;

    fn entry(name: &str, size: u64, width: u32, height: u32) -> SimilarImagesAntiDuplEntry {
        SimilarImagesAntiDuplEntry {
            path: PathBuf::from(name),
            size,
            width,
            height,
            modified_date: 0,
            side: 32,
            pixels: Vec::new(),
            fast: Vec::new(),
            pixel_hash: 0,
            blockiness: None,
            blurring: None,
            difference: 0,
        }
    }

    #[test]
    fn union_builds_one_group() {
        let entries = vec![entry("a", 10, 10, 10), entry("b", 20, 10, 10), entry("c", 30, 10, 10)];
        let mut dsu = DisjointSet::new(entries.len());
        dsu.union(0, 1);
        dsu.union(1, 2);
        let groups = collect_groups(&entries, dsu, &[1.0, 2.0, 3.0]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 3);
        assert_eq!(groups[0][0].difference, 1000);
    }

    #[test]
    fn singletons_are_removed() {
        let entries = vec![entry("a", 10, 10, 10), entry("b", 20, 10, 10)];
        let groups = collect_groups(&entries, DisjointSet::new(2), &[0.0, 0.0]);
        assert!(groups.is_empty());
    }

    #[test]
    fn same_size_filter_keeps_one() {
        let groups = vec![vec![entry("a", 10, 1, 1), entry("b", 10, 2, 2)]];
        assert!(exclude_items_with_same_size(groups).is_empty());
    }

    #[test]
    fn basis_points_round_up() {
        assert_eq!(to_basis_points(0.0), 0);
        assert_eq!(to_basis_points(0.0001), 1);
        assert_eq!(to_basis_points(1.2345), 1235);
    }

    #[test]
    fn equal_size_groups_have_a_deterministic_order() {
        let entries = vec![entry("b1", 50, 1, 1), entry("b2", 50, 1, 1), entry("a1", 50, 1, 1), entry("a2", 50, 1, 1)];
        let best = vec![0.0; entries.len()];
        let mut orders = Vec::new();
        for _ in 0..20 {
            let mut dsu = DisjointSet::new(entries.len());
            dsu.union(0, 1);
            dsu.union(2, 3);
            let order: Vec<String> = collect_groups(&entries, dsu, &best)
                .iter()
                .map(|group| group[0].path.to_string_lossy().to_string())
                .collect();
            orders.push(order);
        }

        assert!(orders.iter().all(|order| order == &orders[0]), "{orders:?}");
        assert_eq!(orders[0], vec!["a1", "b1"]);
    }
}
