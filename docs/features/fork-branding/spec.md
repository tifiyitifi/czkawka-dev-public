# Fork branding - requirements

- WHEN Krokiet starts, THE SYSTEM SHALL show `Czkawka ImgPlus - Data Cleaner` as the window
  title for every configured language.
- THE SYSTEM SHALL NOT read a locale-specific title that can restore the upstream Krokiet
  branding.
- THE SYSTEM SHALL keep the Slint fallback title identical to the Rust constant.
- WHEN the fork stores settings or cache files, THE SYSTEM SHALL use the `Czkawka ImgPlus`
  application name instead of the upstream `krokiet` name.

## Non-goals

- Renaming the Czkawka engine, the Krokiet GUI or the Cargo binaries.
- Changing the About page or help text in this feature.
