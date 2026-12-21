# Window layout

Fork-only adjustments to the main window chrome: the bottom paths panel can be resized and its
divider lines up with the preview splitter, and the hidden result view no longer reserves space.

## Code map

```text
krokiet/ui/components/panel_splitter.slint   width and height splitters
krokiet/ui/screens/bottom_panel.slint        included/excluded paths panel
krokiet/ui/screens/included_paths.slint      path lists
krokiet/ui/main_window.slint                 splitter placement and panel height
krokiet/src/settings/model.rs                bottom_panel_height
docs/features/window-layout/
```

## Upstream seams

- `krokiet/ui/main_window.slint`
- `krokiet/ui/screens/bottom_panel.slint`
- `krokiet/ui/screens/included_paths.slint`
- `krokiet/ui/components/panel_splitter.slint`
- `krokiet/ui/globals/settings.slint`
- `krokiet/src/settings/model.rs`
- `krokiet/src/settings/mod.rs`

## Reading order

`rules.md`, then `spec.md`, then `testing.md`.
