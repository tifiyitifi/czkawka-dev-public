# Fork branding - rules

| Id | Tier | Requirement | Example | Failure shape | Platform | Source | Coverage |
| --- | --- | --- | --- | --- | --- | --- | --- |
| BR1 | T1 | WHEN Krokiet starts, THE SYSTEM SHALL show `Czkawka ImgPlus - Data Cleaner` in every language. | A Chinese or English UI shows the same title. | The upstream `Krokiet (Croquette)` title returns. | windows | - | `F:krokiet/src/common.rs#the_window_title_uses_the_fork_brand` |
| BR2 | T1 | WHEN the fork stores settings or cache files, THE SYSTEM SHALL use the `Czkawka ImgPlus` application name instead of the upstream `krokiet` name. | Windows writes `%APPDATA%\Qarmin\Czkawka ImgPlus\config`; Linux writes `~/.config/czkawkaimgplus`. | Settings split between the upstream and fork folders, or a portable run creates `krokiet` folders. | all | e2e/src/scenarios/cli_scan.rs | `M` |
