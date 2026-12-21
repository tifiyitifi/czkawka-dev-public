use chrono::{Local, TimeZone};
use rfd::MessageDialogResult;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::features::similar_images_antidupl::path_configs_store::{self, SavedPathConfig};
use crate::features::similar_images_antidupl::path_groups;
use crate::{AntiDuplCallabler, AntiDuplSavedConfig, AntiDuplState, MainWindow, flk};

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_path_configs_tab_changed(move |tab| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let state = app.global::<AntiDuplState>();
        state.set_path_text_focus_id(-1);
        state.set_path_groups_tab(tab);
        if tab == 1 {
            refresh(&app);
        }
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_save_current_path_config(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        save_current(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_load_path_config(move |id| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        load(&app, id.as_str());
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_delete_path_config(move |id| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        delete(&app, id.as_str());
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_rename_path_config(move |id, name| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if let Err(error) = path_configs_store::rename(id.as_str(), name.as_str()) {
            app.global::<AntiDuplState>().set_status_text(error.into());
        } else {
            refresh(&app);
        }
    });
}

fn format_when(milliseconds: i64) -> String {
    Local
        .timestamp_millis_opt(milliseconds)
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn summary(saved: &SavedPathConfig) -> String {
    flk!("antidupl_path_configs_entry_summary", paths = saved.included.len(), groups = saved.config.groups.len())
}

pub(crate) fn refresh(app: &MainWindow) {
    let saved = path_configs_store::load_all();
    let rows: Vec<AntiDuplSavedConfig> = saved
        .iter()
        .map(|entry| AntiDuplSavedConfig {
            id: entry.id.clone().into(),
            name: entry.name.clone().into(),
            summary: summary(entry).into(),
            when: format_when(entry.last_used_ms.max(entry.saved_at_ms)).into(),
        })
        .collect();
    let state = app.global::<AntiDuplState>();
    state.set_saved_path_configs(ModelRc::new(VecModel::from(rows)));
    state.set_path_configs_summary(flk!("antidupl_path_configs_count", count = saved.len()).into());
}

fn save_current(app: &MainWindow) {
    let rows = path_groups::rows_of_current_editor(app);
    path_groups::set_config(path_groups::config_of_rows(&rows));
    let custom = crate::settings::collect_settings(app);
    match path_configs_store::save_current(&custom, "") {
        Ok(()) => {
            app.global::<AntiDuplState>().set_status_text(flk!("antidupl_path_configs_saved").into());
            refresh(app);
        }
        Err(error) => app.global::<AntiDuplState>().set_status_text(error.into()),
    }
}

fn load(app: &MainWindow, id: &str) {
    let Some(saved) = path_configs_store::get(id) else {
        app.global::<AntiDuplState>().set_status_text(flk!("antidupl_path_configs_missing").into());
        refresh(app);
        return;
    };

    let result = rfd::MessageDialog::new()
        .set_title(flk!("antidupl_path_configs_confirm_load_title"))
        .set_description(flk!("antidupl_path_configs_confirm_load_message"))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if result != MessageDialogResult::Yes {
        return;
    }

    path_groups::restore_saved(app, &saved);
    path_configs_store::touch(id);
    app.global::<AntiDuplState>()
        .set_status_text(flk!("antidupl_path_configs_loaded", name = saved.name).into());
    refresh(app);
}

fn delete(app: &MainWindow, id: &str) {
    let result = rfd::MessageDialog::new()
        .set_title(flk!("antidupl_path_configs_confirm_delete_title"))
        .set_description(flk!("antidupl_path_configs_confirm_delete_message"))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if result != MessageDialogResult::Yes {
        return;
    }
    if let Err(error) = path_configs_store::delete(id) {
        app.global::<AntiDuplState>().set_status_text(error.into());
    }
    refresh(app);
}
