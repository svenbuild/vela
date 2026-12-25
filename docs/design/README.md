# Vela design

The look of Vela: the Glyph rice (black, white dots, one red) on part of the
Windows 11 Explorer layout. Density of mockup C, style of mockup A
(`mockups-phase1.html`).

| File | What it is |
| --- | --- |
| `src/styles/tokens.css` | All colours, sizes, fonts and motion as CSS custom properties. Use only these. The app and `spec.html` load the same file. |
| `spec.html` | The visual spec at real size (1440 px window). It wins over this README when they disagree. |
| `public/fonts/` | Doto, Space Grotesk, Space Mono (SIL OFL 1.1, `public/fonts/OFL.txt`), shipped with the app. |

The sizes, fonts and colours below are the defaults. The Appearance settings
(`src/modules/appearance`) change them through the same tokens: density, text
size, corners, gap, borders, fonts per role, own colours, presets, effects.

## Colour

- Nine palette roles from Glyph: `bg s1 s2 s3 mute grey fg` plus `accent` and
  `red`, with `ink` (text on an `fg` pill) and `on-accent`. Everything else in
  `tokens.css` is derived from them.
- At runtime Vela reads `$XDG_STATE_HOME/rice/glyph.json`, builds the palette
  the same way Glyph does (`Theme.qml`, `schemes.js`) and sets the role
  variables on `<html>`. Without Glyph the defaults apply.
- Light theme: same layout, greys reversed (`data-theme="light"`). The white
  pill becomes a black pill.
- Colour is a highlight, never a surface. No gradients, no shadows; panels are
  separated by the `bg` gap or a 1 px `s3` line.

## The red dot rule

- `accent` appears exactly once on screen: a 6 px dot on the active tab of the
  focused pane, in place of the tab icon. It moves when focus moves.
- On a page without panes (settings) the dot marks the active section.
- `red` is for alarms only: a failed operation, a destructive confirm, a drive
  over 90 %. In the default palette red and accent are the same colour, in
  other palettes they differ.

## Pills

- A **white pill** (`fg` fill, `ink` text) marks the one current thing in a
  group: selected rows in the focused pane, the active nav item, the chosen
  segment, the highlighted menu item, the primary button (New, Continue,
  Apply), an open dropdown trigger.
- Adjacent selected rows join into one shape (inner corners square).
- Several selected rows in a row join into one block with small corners (`--vela-r-thumb`); a single selected row stays a pill. Selection in an unfocused pane turns into an `s3` pill. Hover is `s2`.
- Fields, tabs, segmented tracks and secondary buttons are `s2` pills. Every
  row, tab, field and button is fully round; only panels, menus, dialogs and
  thumbnails use the radius tokens.
- Icon-only buttons are circles. On/off icon buttons (split, details pane)
  are `s2` circles that turn white when on.

## Layout

- Command bar (40) on top acts on the focused pane: New, cut, copy, paste,
  rename, delete, Sort, View, Filter, more; split and details pane
  toggles and the window buttons on the right. LAN share and the status
  center show a button there only while they are in use.
- Floating panels on `bg` with a 6 px gap: navigation pane (208), file panes,
  details pane (248). Panel radius 16, scaled by Glyph's corners setting.
- Each pane: tab strip (30, tabs 26), nav row (34: back, forward, up, refresh,
  breadcrumb, search), column header (22), rows (26), status line (22).
- Split: up to 16 panes, nested horizontal or vertical splits. A pane is at
  least 280 × 180 px; below 600 px width the Type column hides. The focused
  pane gets a 1 px `s3` border and the dot.

## Typography

| Use | Font | Size |
| --- | --- | --- |
| Numbers and short words (clock, percent, octal mode, settings sections, gallery months) | Doto, `font-variation-settings: "ROND" 100, "wght" 900`, line height 0.85 | 26 (never smaller), 40, 72 |
| All running UI text | Space Grotesk 400, 500 for titles, 300 for the greeting | 13 default, 12 secondary, 15 dialog titles, 30 greeting |
| Labels: column heads, section labels, status line, buttons, segments, shortcuts | Space Mono, upper case, tracking 0.14em | 10, 11 for buttons |
| Dates, sizes, modes in rows | Space Mono, normal case | 11.5 |

Doto must be loaded with `@font-face` from the bundled file: as a system font
its ROND axis is ignored and the dots render square. The `font` shorthand
resets `font-variation-settings`, so set the axes after it. File names are
never upper-cased.

## Motion

- One curve, Glyph "glide": `cubic-bezier(0.25, 1, 0.5, 1)`, 140 ms.
- Hover enters instantly and leaves in 140 ms. Menus and dialogs fade and
  move 4 px. Page changes 280 ms; the cards of a page start 20 ms apart, the
  last one after 140 ms. Pane resize and scrolling are never animated.
- With reduced motion from the system, everything is instant.

## Icons

- [Lucide](https://lucide.dev) (`@lucide/vue`, already a dependency), stroke
  1.7. From 32 px up use `absoluteStrokeWidth` so the line stays 1.7 px.
- Idle icons are `grey`, icons on a white pill are `ink`, disabled are `mute`.
- Folders: lucide `folder`, filled `s3` with a `grey` line, the same shape at
  every size (16 to 192). No coloured folders. On a white pill the fill drops.
- Files: the built-in type icons (`src/components/icons/file-type-icons.ts`):
  the lucide `file` page in the type colour with a hand-drawn glyph, the same
  line as Lucide. From 48 px the glyph moves up and the extension in Space Mono
  sits below it; unknown files show the plain page with the extension. Images
  and videos show thumbnails from 32 px (Tiles) up, on an `s1` square with the dot grid.
- View sizes: details, list and small icons 16 (row 26); tiles 32 (tile 56);
  medium 48; large 96; extra large 192.

## Menus and dialogs

- Menus: `s1`, 1 px `s3` border, radius 14, padding 6, items 26 high, icon
  16 on the left, shortcut in Space Mono on the right, submenus with a
  chevron. Radio choices show a 6 px dot, toggles a check.
- File context menu order (Windows 11): Open, Open with, icon row (cut, copy,
  rename, share, delete), Compress to, Copy as path, Pin to Quick access, Add
  tag, Properties, More.
- Dialogs: `s1`, 1 px border, radius 16, title Space Grotesk 15, buttons at the
  bottom right with the primary as a white pill. The window behind gets the
  `--vela-scrim`.
- Progress: a row of 4 px Glyph dots, the percent in Doto.

## Renders

To look at a section, render `spec.html` with headless Chromium:

```sh
chromium --headless --hide-scrollbars --virtual-time-budget=5000 \
  --window-size=1480,2600 --screenshot=out.png spec.html
```
