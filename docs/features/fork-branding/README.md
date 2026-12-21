# Fork branding

Status: implemented for the Windows Krokiet desktop build.

The fork shows one language-neutral window title, `Czkawka ImgPlus - Data Cleaner`, in every
UI language. This keeps the product identity stable while translated feature strings continue
to come from Fluent.

The title is a Rust constant used by `connect_translation.rs`; the Slint fallback carries the
same text so a missing translation cannot restore the upstream title.

The same application name drives the config and cache folders: Windows uses
`%APPDATA%\Qarmin\Czkawka ImgPlus\config` and `%LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache`,
Linux uses `~/.config/czkawkaimgplus` and the matching cache folder. The e2e CLI scenario checks
the saved `config_general.json` path.

The old English `main_window_title` key was removed. Other locales may still contain it until
the next Crowdin update, but it is no longer read.
