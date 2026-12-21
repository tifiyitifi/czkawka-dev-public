use slint::ComponentHandle;

use crate::features::similar_images_antidupl::path_groups::{
    add_group, apply, delete_group, get_anchor, group_id_at, move_path, move_paths_to_group, move_selected, open, read_rows, reset, set_anchor, set_path_menu_state, update_rows,
};
use crate::features::similar_images_antidupl::path_selection;
use crate::{AntiDuplCallabler, AntiDuplState, MainWindow};

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_open_path_groups(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        open(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_close_path_groups(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let state = app.global::<AntiDuplState>();
        state.set_path_text_focus_id(-1);
        state.set_path_groups_visible(false);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_add_path_group(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        add_group(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_delete_path_group(move |row_index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        delete_group(&app, row_index);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_move_selected_to_group(move |target_index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        move_selected(&app, target_index);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_move_path_to_group(move |path, group_id| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        move_path(&app, path.as_str(), group_id);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_path_row_clicked(move |index, control, shift| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        let mut anchor = get_anchor();
        path_selection::click(&mut rows, &mut anchor, usize::try_from(index).unwrap_or(usize::MAX), control, shift);
        set_anchor(anchor);
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_path_row_right_clicked(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let row_index = usize::try_from(index).unwrap_or(usize::MAX);
        let mut rows = read_rows(&app);
        if !rows.get(row_index).is_some_and(|row| row.kind == 1 && row.selected) {
            let mut anchor = get_anchor();
            path_selection::click(&mut rows, &mut anchor, row_index, false, false);
            set_anchor(anchor);
            update_rows(&app, &rows);
        }
        let group_row = i32::try_from(path_selection::header_of_row(&rows, row_index)).unwrap_or(-1);
        set_path_menu_state(&app, 0, group_row, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_path_group_right_clicked(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let rows = read_rows(&app);
        set_path_menu_state(&app, 1, index, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_path_marquee_select(move |start, delta_y, additive| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        let start = usize::try_from(start).unwrap_or(0);
        let end = path_selection::range_end(start, delta_y);
        let mut anchor = get_anchor();
        path_selection::marquee(&mut rows, &mut anchor, start, end, additive);
        set_anchor(anchor);
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_select_all_path_rows(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        path_selection::select_all(&mut rows);
        set_anchor(rows.iter().find(|row| row.kind == 1).map(|row| row.path.to_string()));
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_clear_path_row_selection(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        path_selection::clear(&mut rows);
        set_anchor(None);
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_select_path_group(move |group_row| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        let header = usize::try_from(group_row).unwrap_or(usize::MAX);
        path_selection::select_group(&mut rows, header, false);
        set_anchor(
            rows.iter()
                .skip(header.saturating_add(1))
                .take_while(|row| row.kind == 1)
                .find(|row| row.selected)
                .map(|row| row.path.to_string()),
        );
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_set_path_folder_rule(move |rule| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        path_selection::set_folder_rule(&mut rows, rule);
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_set_path_recursion(move |recursive| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut rows = read_rows(&app);
        path_selection::set_recursion(&mut rows, recursive);
        update_rows(&app, &rows);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_remove_selected_from_group(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let rows = read_rows(&app);
        let paths = path_selection::selected_paths(&rows);
        move_paths_to_group(&app, &paths, -1);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_move_group_paths(move |group_row, target_index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let rows = read_rows(&app);
        let header = usize::try_from(group_row).unwrap_or(usize::MAX);
        let paths: Vec<String> = path_selection::group_path_indices(&rows, header)
            .iter()
            .filter_map(|index| rows.get(*index).map(|row| row.path.to_string()))
            .collect();
        move_paths_to_group(&app, &paths, group_id_at(&app, target_index));
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_reset_path_rules(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        reset(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_apply_path_groups(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        apply(&app);
    });

    app.global::<AntiDuplCallabler>().on_to_transfer(slint::DataTransfer::from);
    app.global::<AntiDuplCallabler>().on_transfer_text(|data| data.plain_text().unwrap_or_default());
}
