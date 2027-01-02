# Sandcastle v3 story workspace: design hand-off

## What these files are

- `sketchbook.html`: a static, clickable **prototype** of the story workspace (Phase 1 screen). It is a design reference, not app code. Open it in a browser. The theme menu in the top bar switches between Sketchbook and Blush, light and dark.
- `tokens.css`: semantic CSS variables (two color themes with light and dark, type scale, spacing, radii, icons, component sizes). Copy it into the app as-is.
- `sketchbook.dc.html`: the same design in the Claude design-canvas format. Ignore it for app work.

The full product spec is the "Sandcastle Frontend Design Prompt". This file only covers what the prototype shows.

## How to use this in the Svelte app

1. Import `tokens.css` once globally. On `<html>`, set `data-theme` (`sketchbook` or `blush`) and `data-mode` (`light` or `dark`). With neither set you get Sketchbook light.
2. Rebuild each component below as a Svelte component with scoped CSS that uses only these tokens.
3. **Do not copy the prototype's HTML wholesale or its `<script>`.** The script only fakes interactions. State comes from the Rust backend via Tauri. The frontend does not run a narrative engine.
4. Name mapping: in the prototype, the classes `.th-sketch` / `.th-blush` = `data-theme` and `.m-light` / `.m-dark` = `data-mode`, and short names map to tokens: `--bg-side` → `--bg-sidebar`, `--bg-sunk` → `--bg-sunken`, `--text` → `--text-primary`, `--text-2` → `--text-secondary`, `--accent-ink` → `--accent-contrast`, `--mood-a/b/c` → `--mood-calm/happy/tense`, `--r-sm/md` → `--radius-sm/md`, `--ctl` → `--control-height`.

## Themes

- A theme is a set of color values for the same variable names. Components only use the variable names, so a new theme needs no component changes.
- `tokens.css` has two themes, each with a light and a dark block: **Sketchbook** (default: neutral gray, yellow accent) and **Blush** (pink-cream, brown accent).
- Every theme must define every color variable in both modes, including `--mood-ink` and `--accent-contrast`, and keep text contrast at 4.5:1 or more.
- To add a theme: copy Blush's two blocks, change the `data-theme` value and the colors. Later, a user theme from Settings can be loaded the same way.
- Non-color tokens (type, spacing, radii, sizes) are shared by all themes.

## Design rules to keep

- Separate regions by background color, not borders or divider lines.
- No pill-shaped buttons, no gradients, no glass, no floating cards, no purple, no app wordmark.
- Navigation stays neutral: active item = `--bg-active`, never the accent.
- Accent (`--accent`) is for one primary action at a time: send button, active tab, active branch charm, choice numbers. Text on an accent fill uses `--accent-contrast`.
- Icons: stroke icons, `--icon-size`, stroke `--icon-stroke`, `currentColor`.
- Mood stickers and line doodles carry the personality. Keep them small and never louder than the text.

## Components

| Component | Where | Main tokens |
|---|---|---|
| AppShell | 3 columns: left sidebar, main, right sidebar | `--bg-app` |
| LeftSidebar | left; nav top, recent stories middle (scrolls), persona + settings bottom (anchored) | `--bg-sidebar`, `--sidebar-left-width` |
| NavItem | left sidebar top; icon + label | `--text-secondary`, `--bg-hover`, `--bg-active` |
| StoryListItem | left sidebar middle; face sticker, title, menu button on hover | `--bg-main` (active), `--mood-*` |
| PersonaButton | left sidebar bottom | `--bg-sunken`, `--accent` |
| TopBar | top of main; sidebar toggles at both ends, story title + chapter, display-mode switch, theme menu (prototype only; in the app this belongs in Settings > Appearance) | `--topbar-height` |
| BranchCharms | hangs under the top bar; one charm per branch + add charm | `--bg-sunken`, `--accent` (active) |
| DisplayModeSwitch | top bar; Narrative / Game segmented control | `--bg-sunken`, `--bg-main` |
| ChapterHeader | narrative top; title, time range, line doodle | `--accent-soft`, `--fs-page-heading` |
| TimeMarker | narrative; fictional time chip with clock icon | `--bg-sunken`, `--fs-caption` |
| NarrationEntry | narrative; plain paragraph, no bubble | `--font-story`, `--lh-story` |
| DialogueEntry | narrative; mood sticker + speaker name, indented line, actions in italics | `--mood-*`, `--text-secondary` |
| UserEntry | narrative; same as dialogue, line highlighted | `--accent-soft` |
| EntryActions | appears on hover/focus at an entry's top right: edit, regenerate, copy, branch, more | `--bg-sidebar`, `--shadow-popover` |
| PhoneMessageCard | narrative, inline; icon, sender, fictional time, text, "Open thread" | `--bg-sunken`, `--accent` |
| SystemEvent | narrative; e.g. "Memory saved", small and muted | `--text-secondary` |
| SceneTransition | narrative; centered label between squiggles | `--text-primary` |
| ChoiceGroup | under the last AI entry; numbered tiles | `--bg-sunken`, `--accent`, `--choice-min-height` |
| Composer | bottom of main; textarea, attach, target character, generation settings, send/continue, stop | `--bg-sunken`, `--accent` |
| GameView | replaces narrative in Game mode; background, character art, text box, choices, side panels with empty states | same tokens |
| RightSidebar | right; horizontal icon tab bar (7 tabs + overflow), scrolling tab content | `--bg-sidebar`, `--sidebar-right-width` |
| OverviewTab | right sidebar; Story config, World information, Memo, Author's note, Regex scripts, Export, Delete story | `--bg-sunken` sections, `--accent-soft` for Author's note, `--danger` |

## Interactions mocked in the prototype

- Show/hide left and right sidebars (on narrow screens they open as overlays).
- Theme menu: Sketchbook or Blush, light or dark.
- Narrative/Game display mode switch.
- Picking a choice hides the other options (canvas version also adds the user turn and a fake streaming reply).
- Switching branches by clicking a charm.
- Hover/focus on an entry shows its action toolbar.

The real rules for choices (show all again when the message becomes last, read-only when not last) and for Continue vs Send are in the design prompt, section 7.

## Not done yet

- Right sidebar tabs other than Overview (Chapters, Timeline & Branches, Cast, Memory, Phone, Context, overflow items).
- Sidebar resize: the handle is drawn but dragging does nothing.
- Real mobile layout (drawers/sheets, composer above the keyboard); the prototype only overlays the sidebars.
- Context menus, dialogs (delete story confirmation), tooltips, toasts, task center, empty/loading/error states.
- Other pages (Home, Stories, Characters, Phone, Library, World Information, Settings).
