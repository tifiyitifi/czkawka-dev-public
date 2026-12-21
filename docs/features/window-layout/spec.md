# Window layout - requirements

## Bottom paths panel

- A horizontal splitter sits between the status line and the included/excluded paths panel.
- Dragging it changes the panel height between 80 px and 60% of the window height.
- The height is persisted in the active preset and restored on the next start.
- Double-clicking the splitter resets the height to 180 px.
- The path lists fill the panel, so a taller panel shows more path rows.

## Divider alignment

- The divider between the included and excluded paths follows the preview width ratio:
  `left panel + content * (1 - preview ratio)`.
- When the preview is hidden the divider falls back to the middle of the content area, so both
  path lists stay usable.

## Hidden result views

- Slint layouts do not skip invisible children. A layout item starts at its preferred height and
  is only shrunk when space is missing, so the hidden list/grid view SHALL zero its
  `preferred-height`, `min-height` and `max-height` instead of relying on `visible` alone.
