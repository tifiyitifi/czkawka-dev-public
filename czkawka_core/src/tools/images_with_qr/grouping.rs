use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use hamming_bitwise_fast::hamming_bitwise_fast;

use crate::common::bk_tree::{BKTree, Metric};
use crate::tools::images_with_qr::{ImHash, ImagesWithQrEntry, QrGroupingMode, QrGroupingOptions, QrImageGroup};
use crate::tools::similar_images::SimilarImagesParameters;

struct Hamming;

impl Metric<ImHash> for Hamming {
    fn distance(&self, a: &ImHash, b: &ImHash) -> u32 {
        hamming_bitwise_fast(a, b)
    }

    fn threshold_distance(&self, a: &ImHash, b: &ImHash, threshold: u32) -> Option<u32> {
        let distance = hamming_bitwise_fast(a, b);
        (distance <= threshold).then_some(distance)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum BucketKey {
    Archive(PathBuf),
    Path(PathBuf),
    Payload { payloads: Vec<String>, cluster: bool },
    ArchiveAndPayload { archive: PathBuf, payloads: Vec<String> },
}

pub(crate) fn group_entries(entries: BTreeMap<String, ImagesWithQrEntry>, params: &SimilarImagesParameters, options: QrGroupingOptions) -> Vec<QrImageGroup> {
    let archive_scan = entries.values().any(|entry| entry.archive.is_some());
    let effective_mode = options.effective_mode(archive_scan);
    let mut by_bucket: BTreeMap<BucketKey, Vec<ImagesWithQrEntry>> = BTreeMap::new();
    for mut entry in entries.into_values() {
        entry.payloads.sort();
        entry.payloads.dedup();
        let key = bucket_key(&entry, options, effective_mode);
        by_bucket.entry(key).or_default().push(entry);
    }

    let mut groups = Vec::new();
    for (key, bucket) in by_bucket {
        match key {
            BucketKey::Archive(archive) => {
                let payloads = union_payloads(&bucket);
                groups.push(make_group(payloads, bucket, false, Some(archive)));
            }
            BucketKey::Path(path) => {
                let payloads = union_payloads(&bucket);
                groups.push(make_group(payloads, bucket, false, Some(path)));
            }
            BucketKey::Payload { payloads, cluster } => {
                if cluster {
                    groups.extend(cluster_bucket(payloads, bucket, params.max_difference, None));
                } else {
                    groups.push(make_group(payloads, bucket, false, None));
                }
            }
            BucketKey::ArchiveAndPayload { archive, payloads } => {
                groups.extend(cluster_bucket(payloads, bucket, params.max_difference, Some(archive)));
            }
        }
    }

    let path_scoped = effective_mode == QrGroupingMode::Path
        || (archive_scan && effective_mode == QrGroupingMode::VisualHash && options.compare_within_archive && !options.compare_across_archives);
    sort_groups(&mut groups, path_scoped);
    groups
}

fn bucket_key(entry: &ImagesWithQrEntry, options: QrGroupingOptions, effective_mode: QrGroupingMode) -> BucketKey {
    match effective_mode {
        QrGroupingMode::Path => match &entry.archive {
            Some(member) => BucketKey::Archive(member.archive_path.clone()),
            None => BucketKey::Path(entry.path.parent().unwrap_or_else(|| std::path::Path::new("")).to_path_buf()),
        },
        QrGroupingMode::Content => BucketKey::Payload {
            payloads: entry.payloads.clone(),
            cluster: false,
        },
        QrGroupingMode::VisualHash => match &entry.archive {
            None => BucketKey::Payload {
                payloads: entry.payloads.clone(),
                cluster: true,
            },
            Some(member) => {
                let archive = member.archive_path.clone();
                if options.compare_across_archives {
                    BucketKey::Payload {
                        payloads: entry.payloads.clone(),
                        cluster: true,
                    }
                } else if options.compare_within_archive {
                    BucketKey::ArchiveAndPayload {
                        archive,
                        payloads: entry.payloads.clone(),
                    }
                } else {
                    BucketKey::Payload {
                        payloads: entry.payloads.clone(),
                        cluster: false,
                    }
                }
            }
        },
    }
}

fn union_payloads(entries: &[ImagesWithQrEntry]) -> Vec<String> {
    let mut payloads: Vec<String> = entries.iter().flat_map(|entry| entry.payloads.iter().cloned()).collect();
    payloads.sort();
    payloads.dedup();
    payloads
}

fn sort_groups(groups: &mut [QrImageGroup], path_scoped: bool) {
    if path_scoped {
        groups.sort_by(|left, right| {
            let left_path = left.scope_path.as_deref();
            let right_path = right.scope_path.as_deref();
            left_path
                .cmp(&right_path)
                .then_with(|| right.total_size().cmp(&left.total_size()))
                .then_with(|| left.payloads.cmp(&right.payloads))
                .then_with(|| match (left.files.first(), right.files.first()) {
                    (Some(left), Some(right)) => ImagesWithQrEntry::cmp_order(left, right),
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                })
        });
    } else {
        groups.sort_by(|left, right| {
            right.total_size().cmp(&left.total_size()).then_with(|| match (left.files.first(), right.files.first()) {
                (Some(left), Some(right)) => ImagesWithQrEntry::cmp_order(left, right),
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (Some(_), None) => std::cmp::Ordering::Greater,
            })
        });
    }
}

fn cluster_bucket(payloads: Vec<String>, entries: Vec<ImagesWithQrEntry>, tolerance: u32, scope_path: Option<PathBuf>) -> Vec<QrImageGroup> {
    if entries.len() == 1 {
        return vec![make_group(payloads, entries, true, scope_path)];
    }

    let mut hash_indices: HashMap<ImHash, Vec<usize>> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        for hash in &entry.hashes {
            hash_indices.entry(hash.clone()).or_default().push(index);
        }
    }

    let mut tree = BKTree::new(Hamming);
    for hash in hash_indices.keys() {
        tree.add(hash.clone());
    }

    let mut disjoint_set = DisjointSet::new(entries.len());
    for (hash, indices) in &hash_indices {
        disjoint_set.union_all(indices);
        for (_, similar_hash) in tree.find(hash, tolerance) {
            if similar_hash == hash {
                continue;
            }
            if let Some(similar_indices) = hash_indices.get(similar_hash) {
                disjoint_set.union_all(similar_indices);
                if let (Some(&first), Some(&second)) = (indices.first(), similar_indices.first()) {
                    disjoint_set.union(first, second);
                }
            }
        }
    }

    let mut clusters: HashMap<usize, Vec<ImagesWithQrEntry>> = HashMap::new();
    for (index, entry) in entries.into_iter().enumerate() {
        clusters.entry(disjoint_set.find(index)).or_default().push(entry);
    }

    clusters
        .into_values()
        .map(|cluster| make_group(payloads.clone(), cluster, true, scope_path.clone()))
        .collect()
}

fn make_group(payloads: Vec<String>, mut entries: Vec<ImagesWithQrEntry>, compared: bool, scope_path: Option<PathBuf>) -> QrImageGroup {
    if compared {
        let anchor_index = entries.iter().enumerate().max_by_key(|(_, entry)| entry.size).map_or(0, |(index, _)| index);
        let anchor_hashes = entries.get(anchor_index).map(|entry| entry.hashes.clone()).unwrap_or_default();

        for (index, entry) in entries.iter_mut().enumerate() {
            entry.difference = if index == anchor_index {
                0
            } else {
                min_hash_distance(&anchor_hashes, &entry.hashes).unwrap_or(0)
            };
        }
    } else {
        for entry in &mut entries {
            entry.difference = 0;
        }
    }

    entries.sort_by(|left, right| left.difference.cmp(&right.difference).then_with(|| ImagesWithQrEntry::cmp_order(left, right)));
    QrImageGroup {
        payloads,
        files: entries,
        compared,
        scope_path,
    }
}

fn min_hash_distance(left: &[ImHash], right: &[ImHash]) -> Option<u32> {
    left.iter()
        .flat_map(|left_hash| right.iter().map(move |right_hash| hamming_bitwise_fast(left_hash, right_hash)))
        .min()
}

struct DisjointSet {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

// Every index comes from `0..size` or from `union`, so the vector bounds are structural.
#[expect(clippy::indexing_slicing)]
impl DisjointSet {
    fn new(size: usize) -> Self {
        Self {
            parent: (0..size).collect(),
            rank: vec![0; size],
        }
    }

    fn find(&mut self, index: usize) -> usize {
        if self.parent[index] != index {
            self.parent[index] = self.find(self.parent[index]);
        }
        self.parent[index]
    }

    fn union(&mut self, left: usize, right: usize) {
        let left_root = self.find(left);
        let right_root = self.find(right);
        if left_root == right_root {
            return;
        }

        match self.rank[left_root].cmp(&self.rank[right_root]) {
            std::cmp::Ordering::Less => self.parent[left_root] = right_root,
            std::cmp::Ordering::Greater => self.parent[right_root] = left_root,
            std::cmp::Ordering::Equal => {
                self.parent[right_root] = left_root;
                self.rank[left_root] += 1;
            }
        }
    }

    fn union_all(&mut self, indices: &[usize]) {
        let Some((&first, rest)) = indices.split_first() else {
            return;
        };
        for &index in rest {
            self.union(first, index);
        }
    }
}
