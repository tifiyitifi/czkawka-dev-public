// Fork-only vertical feature slices. Keep each slice self-contained and delete it as a whole.
pub(crate) mod app_update;
pub(crate) mod images_with_qr;
// fork: session
pub(crate) mod session;
// fork: result-reveal
pub(crate) mod result_reveal;
// fork: result-selection
pub(crate) mod result_selection;
// fork: similar-images-antidupl
pub(crate) mod similar_images_antidupl;
// fork: thumbnail-grid
pub(crate) mod thumbnail_grid;
