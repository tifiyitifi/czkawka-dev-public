use std::collections::BTreeSet;
use std::sync::Mutex;

use slint::ComponentHandle;

use super::selection_ops::{RowIdentity, current_focus, mark_indices, row_identity, unchanged_target_indices};
use crate::{ActiveTab, Callabler, GuiState, MainWindow, Settings};

struct PendingShiftMark {
    tab: ActiveTab,
    targets: Vec<(usize, RowIdentity)>,
}

static PENDING_SHIFT_MARK: Mutex<Option<PendingShiftMark>> = Mutex::new(None);

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_shift_mark_confirmed(move |dont_show_again| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if dont_show_again {
            app.global::<Settings>().set_show_shift_mark_confirmation(false);
        }
        let Some(pending) = PENDING_SHIFT_MARK.lock().expect("shift mark mutex poisoned").take() else {
            return;
        };
        let model = pending.tab.get_tool_model(&app);
        let targets = unchanged_target_indices(&model, pending.tab, &pending.targets);
        mark_indices(&app, pending.tab, &targets);
    });
}

/// Returns false when the highlight is too small and the caller should toggle the clicked tile.
pub(crate) fn request(app: &MainWindow) -> bool {
    let active_tab = app.global::<GuiState>().get_active_tab();
    let focus = current_focus(app, active_tab);
    let targets = bulk_targets(&focus);
    if targets.len() < 2 {
        *PENDING_SHIFT_MARK.lock().expect("shift mark mutex poisoned") = None;
        return false;
    }
    if prompt_required(app.global::<Settings>().get_show_shift_mark_confirmation(), &targets) {
        let model = active_tab.get_tool_model(app);
        let identified = targets.iter().filter_map(|index| Some((*index, row_identity(&model, active_tab, *index)?))).collect();
        *PENDING_SHIFT_MARK.lock().expect("shift mark mutex poisoned") = Some(PendingShiftMark {
            tab: active_tab,
            targets: identified,
        });
        app.invoke_open_shift_mark_confirmation();
    } else {
        mark_indices(app, active_tab, &targets);
    }
    true
}

fn bulk_targets(focus: &BTreeSet<usize>) -> Vec<usize> {
    focus.iter().copied().collect()
}

fn prompt_required(show_explanation: bool, targets: &[usize]) -> bool {
    show_explanation && targets.len() >= 2
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, SharedString, VecModel};

    use super::*;
    use crate::SingleMainListModel;
    use crate::common::StrDataSimilarImages;

    fn model_with_rows(names: &[&str]) -> ModelRc<SingleMainListModel> {
        let rows: Vec<SingleMainListModel> = names
            .iter()
            .map(|name| {
                let mut strings = vec![SharedString::default(); 6];
                strings[StrDataSimilarImages::Name as usize] = (*name).into();
                strings[StrDataSimilarImages::Path as usize] = "dir".into();
                SingleMainListModel {
                    val_str: ModelRc::new(VecModel::from(strings)),
                    ..Default::default()
                }
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }

    #[test]
    fn every_highlighted_item_becomes_a_target() {
        let focus = BTreeSet::from([2, 5, 9]);
        assert_eq!(bulk_targets(&focus), vec![2, 5, 9]);
    }

    #[test]
    fn the_explanation_needs_at_least_two_highlighted_items() {
        assert!(!prompt_required(true, &[3]));
        assert!(prompt_required(true, &[3, 7]));
        assert!(!prompt_required(false, &[3, 7]));
    }

    #[test]
    fn a_target_whose_row_changed_is_dropped() {
        let model = model_with_rows(&["a.jpg", "b.jpg"]);
        let targets = vec![
            (0, row_identity(&model, ActiveTab::SimilarImages, 0).unwrap()),
            (
                1,
                RowIdentity {
                    path: "dir".into(),
                    name: "gone.jpg".into(),
                },
            ),
        ];

        assert_eq!(unchanged_target_indices(&model, ActiveTab::SimilarImages, &targets), vec![0]);
    }
}
