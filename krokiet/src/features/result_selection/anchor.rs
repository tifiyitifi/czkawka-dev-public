use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use crate::ActiveTab;

static ANCHORS: LazyLock<RwLock<HashMap<ActiveTab, usize>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

fn lock() -> std::sync::RwLockWriteGuard<'static, HashMap<ActiveTab, usize>> {
    ANCHORS.write().expect("Result selection anchor lock poisoned")
}

pub(crate) fn set(active_tab: ActiveTab, anchor: Option<usize>) {
    let mut anchors = lock();
    match anchor {
        Some(index) => {
            anchors.insert(active_tab, index);
        }
        None => {
            anchors.remove(&active_tab);
        }
    }
}

pub(crate) fn get(active_tab: ActiveTab) -> Option<usize> {
    ANCHORS.read().expect("Result selection anchor lock poisoned").get(&active_tab).copied()
}

pub(crate) fn reset(active_tab: ActiveTab) {
    lock().remove(&active_tab);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anchor_is_kept_per_tab() {
        reset(ActiveTab::DuplicateFiles);
        reset(ActiveTab::SimilarImages);

        set(ActiveTab::DuplicateFiles, Some(3));
        set(ActiveTab::SimilarImages, Some(7));

        assert_eq!(get(ActiveTab::DuplicateFiles), Some(3));
        assert_eq!(get(ActiveTab::SimilarImages), Some(7));

        reset(ActiveTab::DuplicateFiles);
        assert_eq!(get(ActiveTab::DuplicateFiles), None);
        assert_eq!(get(ActiveTab::SimilarImages), Some(7));
    }

    #[test]
    fn setting_none_clears_the_anchor() {
        set(ActiveTab::BigFiles, Some(1));
        set(ActiveTab::BigFiles, None);
        assert_eq!(get(ActiveTab::BigFiles), None);
    }
}
