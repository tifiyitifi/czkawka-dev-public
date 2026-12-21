// The portal implementation replaces trash::delete on Linux, leaving the dependency unused there
#[cfg(all(feature = "xdg_portal_trash", target_os = "linux"))]
use trash as _;

pub mod common;
pub mod helpers;
pub mod localizer_core;
pub mod tools;

pub mod re_exported {
    pub use image_hasher::{FilterType, HashAlg};
    pub use imagia::ops::Filter as ResizeFilter;
    pub use imagia::{ColorType, Image};
}

pub const CZKAWKA_VERSION: &str = env!("CARGO_PKG_VERSION");
// fork: images-with-qr adds the fifteenth result-list tool
// fork: similar-images-antidupl adds the sixteenth result-list tool
pub const TOOLS_NUMBER: usize = 16;
