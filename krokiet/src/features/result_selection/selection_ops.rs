use std::collections::BTreeSet;
use std::sync::Mutex;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{anchor, groups};
use crate::common::IntDataImagesWithQr;
use crate::connect_row_selection::checker::set_number_of_enabled_items;
use crate::connect_row_selection::selection::{SELECTED_ROWS_LIMIT, TOOLS_SELECTION};
use crate::{ActiveTab, Callabler, GuiState, MainWindow, RowMenuContext, SingleMainListModel};

const BULK_MODEL_REPLACE_THRESHOLD: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowIdentity {
    pub(crate) path: SharedString,
    pub(crate) name: SharedString,
}

struct PendingMarkGroup {
    index: usize,
    identity: RowIdentity,
}

static PENDING_MARK_GROUP: Mutex<Option<PendingMarkGroup>> = Mutex::new(None);

pub(crate) fn connect(app: &MainWindow) {
    connect_pointer(app);
    connect_clear_selection(app);
    connect_mark_selection(app);
    connect_mark_group(app);
    connect_select_group(app);
    connect_unselect_group(app);
    connect_marquee(app);
    connect_row_context(app);
}

fn connect_pointer(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_pointer_clicked(move |index, control, shift| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index < 0 {
            return;
        }
        click_at(&app, index as usize, control, shift);
    });
}

fn connect_clear_selection(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_clear_selection(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let active_tab = active_tab(&app);
        apply_focus(&app, active_tab, &BTreeSet::new(), None);
    });
}

fn connect_mark_selection(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_mark_selection(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let active_tab = active_tab(&app);
        let indices: Vec<usize> = current_focus(&app, active_tab).into_iter().collect();
        mark_indices(&app, active_tab, &indices);
    });
}

fn connect_mark_group(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_mark_group(move |index, keep_one| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index < 0 {
            return;
        }
        mark_group_at(&app, index as usize, keep_one);
    });

    let weak = app.as_weak();
    app.global::<Callabler>().on_row_mark_group_confirmation(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index < 0 {
            return;
        }
        let active_tab = active_tab(&app);
        let model = active_tab.get_tool_model(&app);
        let Some(identity) = row_identity(&model, active_tab, index as usize) else {
            return;
        };
        log::debug!("Opening mark-group confirmation for {active_tab:?} row {index}");
        *PENDING_MARK_GROUP.lock().expect("mark group mutex poisoned") = Some(PendingMarkGroup { index: index as usize, identity });
        app.invoke_open_mark_group_confirmation();
    });

    let weak = app.as_weak();
    app.global::<Callabler>().on_row_mark_group_confirmed(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let Some(pending) = PENDING_MARK_GROUP.lock().expect("mark group mutex poisoned").take() else {
            return;
        };
        let active_tab = active_tab(&app);
        let model = active_tab.get_tool_model(&app);
        if row_identity(&model, active_tab, pending.index).as_ref() != Some(&pending.identity) {
            log::debug!("Dropping mark-group confirmation for row {} because the results changed", pending.index);
            return;
        }
        log::debug!("Mark-group confirmation accepted for row {}", pending.index);
        mark_group_at(&app, pending.index, false);
    });
}

fn mark_group_at(app: &MainWindow, index: usize, keep_one: bool) {
    let active_tab = active_tab(app);
    let model = active_tab.get_tool_model(app);
    let plan = groups::mark_group(&model, active_tab.get_is_header_mode(), index, keep_one);
    log::debug!(
        "Marking group on {active_tab:?}: row={index}, rows={}, members={}, reference={}, keep_one={keep_one}",
        model.row_count(),
        plan.members.len(),
        plan.group_is_reference
    );
    mark_indices(app, active_tab, &plan.members);
}

fn connect_select_group(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_select_group(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index < 0 {
            return;
        }
        let active_tab = active_tab(&app);
        let model = active_tab.get_tool_model(&app);
        let Some(group) = groups::group_of(&model, active_tab.get_is_header_mode(), index as usize) else {
            return;
        };
        let focus: BTreeSet<usize> = group.members.clone().collect();
        if focus.is_empty() {
            return;
        }
        let anchor = group.header.unwrap_or(index as usize);
        apply_focus(&app, active_tab, &focus, Some(anchor));
    });
}

fn connect_unselect_group(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_unselect_group(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index < 0 {
            return;
        }
        let active_tab = active_tab(&app);
        let model = active_tab.get_tool_model(&app);
        let current = current_focus(&app, active_tab);
        let focus = groups::unselect_group(&model, active_tab.get_is_header_mode(), index as usize, &current);
        let anchor = anchor::get(active_tab);
        apply_focus(&app, active_tab, &focus, anchor);
    });
}

fn connect_marquee(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_marquee_select(move |first, second, additive| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if first < 0 || second < 0 {
            return;
        }
        let active_tab = active_tab(&app);
        let model = active_tab.get_tool_model(&app);
        let indices = groups::range_members(&model, active_tab.get_is_header_mode(), first as usize, second as usize);
        set_focus_indices(&app, indices, additive);
    });
}

fn connect_row_context(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<Callabler>().on_row_context(move |index| {
        let Some(app) = weak.upgrade() else {
            return RowMenuContext {
                is_header: false,
                has_group: false,
                group_is_reference: false,
                archive_member: false,
                reveal_in_file_manager: false,
            };
        };
        let active_tab = active_tab(&app);
        let model = active_tab.get_tool_model(&app);
        let row_index = index.max(0) as usize;
        let info = groups::row_context(&model, active_tab.get_is_header_mode(), row_index);
        let archive_member = active_tab == ActiveTab::ImagesWithQr
            && model
                .row_data(row_index)
                .is_some_and(|row| row.val_int.iter().nth(IntDataImagesWithQr::ArchiveMember as usize).is_some_and(|value| value != 0));
        RowMenuContext {
            is_header: info.is_header,
            has_group: info.has_group,
            group_is_reference: info.group_is_reference,
            archive_member,
            // fork: result-reveal
            reveal_in_file_manager: reveals_in_file_manager(active_tab),
        }
    });
}

// fork: result-reveal
fn reveals_in_file_manager(active_tab: ActiveTab) -> bool {
    matches!(active_tab, ActiveTab::ImagesWithQr | ActiveTab::SimilarImagesAntiDupl)
}

fn active_tab(app: &MainWindow) -> ActiveTab {
    app.global::<GuiState>().get_active_tab()
}

pub(crate) fn current_focus(app: &MainWindow, active_tab: ActiveTab) -> BTreeSet<usize> {
    let model = active_tab.get_tool_model(app);
    let selection = TOOLS_SELECTION.read().expect("Failed to read selection data");
    let selection = selection.get(&active_tab).expect("Selection data is not initialized");
    if selection.exceeded_limit {
        model.iter().enumerate().filter_map(|(index, row)| row.focused_row.then_some(index)).collect()
    } else {
        selection.selected_rows.iter().copied().collect()
    }
}

pub(crate) fn click_at(app: &MainWindow, index: usize, control: bool, shift: bool) {
    let active_tab = active_tab(app);
    let model = active_tab.get_tool_model(app);
    if index >= model.row_count() {
        return;
    }
    let current = current_focus(app, active_tab);
    let anchor = anchor::get(active_tab);
    let (focus, new_anchor) = groups::click_indices(&model, active_tab.get_is_header_mode(), &current, anchor, index, control, shift);
    apply_focus(app, active_tab, &focus, Some(new_anchor));
}

/// Replaces or extends the focus set with the given indices, for marquee selections.
pub(crate) fn set_focus_indices(app: &MainWindow, indices: BTreeSet<usize>, additive: bool) {
    let active_tab = active_tab(app);
    let model = active_tab.get_tool_model(app);
    let focus = if additive {
        let mut focus = current_focus(app, active_tab);
        focus.extend(indices.iter().copied().filter(|&index| index < model.row_count()));
        focus
    } else {
        indices
    };
    let new_anchor = focus.first().copied();
    apply_focus(app, active_tab, &focus, new_anchor);
}

pub(crate) fn mark_indices(app: &MainWindow, active_tab: ActiveTab, indices: &[usize]) {
    let model = active_tab.get_tool_model(app);
    let mut changed = false;
    for &index in indices {
        let Some(mut row) = model.row_data(index) else {
            continue;
        };
        if row.header_row || row.checked {
            continue;
        }
        row.checked = true;
        model.set_row_data(index, row);
        changed = true;
    }
    if changed {
        let total = model.iter().filter(|row| row.checked).count() as u64;
        set_number_of_enabled_items(app, active_tab, total);
    }
}

pub(crate) fn row_identity(model: &ModelRc<SingleMainListModel>, active_tab: ActiveTab, index: usize) -> Option<RowIdentity> {
    let row = model.row_data(index)?;
    if row.header_row {
        return None;
    }
    Some(RowIdentity {
        path: row.val_str.row_data(active_tab.get_str_path_idx())?,
        name: row.val_str.row_data(active_tab.get_str_name_idx())?,
    })
}

// A deferred confirmation must not act on a row that a rebuild has replaced with another file.
pub(crate) fn unchanged_target_indices(model: &ModelRc<SingleMainListModel>, active_tab: ActiveTab, targets: &[(usize, RowIdentity)]) -> Vec<usize> {
    targets
        .iter()
        .filter(|(index, identity)| row_identity(model, active_tab, *index).as_ref() == Some(identity))
        .map(|(index, _)| *index)
        .collect()
}

fn apply_focus(app: &MainWindow, active_tab: ActiveTab, focus: &BTreeSet<usize>, new_anchor: Option<usize>) {
    let model = active_tab.get_tool_model(app);
    let row_count = model.row_count();
    let focus: BTreeSet<usize> = focus.iter().copied().filter(|&index| index < row_count && !groups::is_header(&model, index)).collect();

    let mut lock = TOOLS_SELECTION.write().expect("Failed to write selection data");
    let selection = lock.get_mut(&active_tab).expect("Selection data is not initialized");
    let current = if selection.exceeded_limit {
        model.iter().enumerate().filter_map(|(index, row)| row.focused_row.then_some(index)).collect()
    } else {
        selection.selected_rows.iter().copied().collect::<BTreeSet<_>>()
    };

    let removed: Vec<usize> = current.difference(&focus).copied().collect();
    let added: Vec<usize> = focus.difference(&current).copied().collect();

    if removed.len() + added.len() > BULK_MODEL_REPLACE_THRESHOLD {
        let new_rows: Vec<SingleMainListModel> = model
            .iter()
            .enumerate()
            .map(|(index, mut row)| {
                row.focused_row = focus.contains(&index);
                row
            })
            .collect();
        active_tab.set_tool_model(app, ModelRc::new(VecModel::from(new_rows)));
    } else {
        for index in removed {
            set_focused(&model, index, false);
        }
        for index in added {
            set_focused(&model, index, true);
        }
    }

    selection.exceeded_limit = focus.len() > SELECTED_ROWS_LIMIT;
    selection.number_of_selected_rows = focus.len();
    selection.selected_rows = if selection.exceeded_limit { Vec::new() } else { focus.iter().copied().collect() };

    drop(lock);
    anchor::set(active_tab, new_anchor);
}

fn set_focused(model: &ModelRc<SingleMainListModel>, index: usize, focused: bool) {
    let Some(mut row) = model.row_data(index) else {
        return;
    };
    if row.focused_row == focused {
        return;
    }
    row.focused_row = focused;
    model.set_row_data(index, row);
}
