// fork: result-selection
pub(crate) mod anchor;
pub(crate) mod groups;
pub(crate) mod marquee;
mod selection_ops;
pub(crate) mod shift_mark;

pub(crate) use selection_ops::{click_at, set_focus_indices};

use crate::MainWindow;

pub(crate) fn connect(app: &MainWindow) {
    selection_ops::connect(app);
    shift_mark::connect(app);
}
