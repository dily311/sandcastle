# Sandcastle Frontend Design Prompt

Build a high-fidelity, interactive HTML prototype of Sandcastle, a local-first AI storytelling and roleplay app for desktop and mobile. Use English for all interface labels and sample content, realistic fictional characters, and mock data. The result must look and behave like a real application. Do not put explanatory annotations, design rationale, slogans, or presentation labels anywhere in the interface.

## 1. Build order

Work in phases. If output length or time is limited, finish phase 1 completely before starting phase 2.

* Phase 1: app shell with both sidebars, story workspace, right sidebar (Overview, Chapters, Cast, Memory, Context), light and dark themes.

* Phase 2: Home, Character library, Character detail, Phone, Timeline and Branches.

* Phase 3: Asset and document library, World information, Settings (including game templates), separate Game page, mobile story workspace.

## 2. Product and terms

Sandcastle is built around stories, characters, and one shared narrative timeline, not isolated chat rooms. The core experience is exploring a living world, not exchanging messages with a chatbot.

* Story: one ongoing narrative with its cast, chapters, memories, world information, and branches. The left sidebar lists recent stories and the right sidebar inspects the active one. A one-on-one chat is simply a story with a cast of one.

* Cast: the characters taking part in a story. A story can have several, and they can be added or removed at any time. The AI writes every cast member’s lines as a single narrator.

* Persona: the user’s own in-story identity (avatar and name).

* World information book: a named collection of lore entries attached to a character or a story.

* Channel: how an event happens (in person, direct message, group chat, phone call, letter, notice).

## 3. Design direction

Combine the simplicity of Notion and Obsidian with a cozy, slightly playful indie personality. The interface is minimal but expressive, calm, content-focused, slightly kitschy without clutter, comfortable for long reading and writing, consistent across desktop and mobile, and customizable through themes and CSS. It must not resemble a corporate SaaS dashboard, a generic AI chatbot, or a messaging app.

## 4. Visual system

**Color**

* Do not rely on borders or divider lines to separate regions.

* Muted accent colors used sparingly. Navigation stays neutral. No purple accents and no gradients.

* Light and dark themes with the same palette logic on every page.

**Typography**

* Scale: display 2.5rem, page heading 2.25rem, section heading 1.5rem, subsection heading 1.125rem, body 1rem, secondary text 0.875rem, caption 0.75rem.

* Build hierarchy with size, weight, and spacing rather than borders. Narrative text must be set for comfortable long reading.

**Components**

* Consistent spacing scale, moderately rounded corners, subtle and purposeful shadows, compact recognizable controls.

* Friendly icons with one consistent stroke weight. Occasional handwritten or sticker-like details are welcome.

* Avoid floating cards, pill-shaped buttons, and glass effects. Decoration must never compete with content.

**Design tokens**

Define semantic CSS variables for surfaces, text, accents, interactive states (hover, active, focus, disabled), typography, spacing, radii, icon sizes, and component dimensions, so users can create themes later.

## 5. Desktop layout

Three regions: left sidebar, main content, right sidebar.

* Each sidebar collapses independently and is resizable. When closed it disappears completely and the main area takes its space. No collapsed icon ribbon and no fixed 44px strip.

* Compact toggle buttons in the top bar of the main area reopen the sidebars (left toggle at the left end, right toggle at the right end).

* No permanent Sandcastle wordmark or app title. No redundant page titles or back buttons.

**Left sidebar** has three stacked regions:

1. Top, page navigation: Home, Stories, Characters, Phone, Library, World Information. Compact items with an icon and a text label. The active page is clearly indicated, never with an accent color.

2. Middle, recent stories. Display the story list the same way as in 1.0. It fills the remaining height and scrolls on its own. It contains a New story button, search, pinned and recent stories, groups or folders, an active indicator, and a contextual menu (rename, archive, delete). It stays available on every page. The Stories page shows all stories as a visual bookshelf.

3. Bottom, anchored regardless of list length: the persona button (current avatar and name) and the settings button.

## 6. Mobile layout

Both sidebars become dismissible drawers or sheets with the same hierarchy. Do not simply shrink the desktop layout. Keep generous reading space, touch targets of at least 44px, and a message composer that stays visible above the keyboard.

## 7. Story workspace (center)

A chronological narrative that feels like a living novel, not a chat log. Entry types: user dialogue, character dialogue, narration, character actions, system events, scene transitions, images, interactive choices, chapter boundaries, and fictional time markers. Narration and dialogue must look different without every entry becoming a message bubble. Several characters can speak in the same scene.

Phone messages appear inline as a small card with a phone icon, sender, fictional time, and the message text, plus a link to the full thread.

**Composer**: compact, with multiline input, one send button, stop, attachments, optional target character chosen from the cast, and generation settings. The send button also works as continue: with empty input it asks the AI to continue the story, and with text it sends the text. There is no regenerate button in the composer and no Say, Do, or Narrate mode switch; the user simply types what they want. Advanced controls stay hidden until needed.

**Entry actions** (on hover or in a menu, never a permanent button row): edit, delete, regenerate, copy, create branch, bookmark, inspect details.

**Choices**: when an AI message contains a `<choices>` block, the interface shows its options as selectable items, and selecting one sends it as the user’s next turn. After an option is selected, only the selected option stays visible in that message and the other options are hidden. If a message that contains choices becomes the active last message of the story, for example because later messages were deleted or because a branch was created or switched to that ends there, all of its options are shown again so the user can choose differently. The backend stores which option was chosen, so this survives reloads and branch switches. A message with choices that is not last and has no selection shows its options as read-only.

## 8. Right sidebar

A horizontal icon tab bar sits at the top. Do not use a vertical icon rail. Tabs have tooltips and clear active states. The bar stays visible while the tab content scrolls on its own, and extra tabs go into an overflow menu.

* Always visible: Overview, Chapters, Timeline and Branches, Cast, Memory, Phone, Context.

* In the overflow menu: Generation, Assets, World Information, Appearance, Assistant.

Design every tab as a compact inspector, not a dashboard: compact vertical controls, consistent input heights and corner radii, few cards, neutral colors for inactive controls. The sidebar can be resized or hidden.

### Overview (default tab)

Sections from top to bottom:

1. **Story configuration.** Two-column rows with the label on the left and the control on the right: API profile (dropdown, add button), model (dropdown, more options), prompt preset (dropdown, button that opens the prompt editor in the Context tab), persona (avatar and name, change button). The selections are copied from the global defaults when the story is created and are independent afterward: changing a default in Settings never changes which profile, model, preset, or persona an existing story uses. A preset itself is not copied: the story points to the original preset, so editing it affects every story that uses it.

2. **World information.** Two labeled groups. Cast-level (attached to a cast character, so it applies in every story where that character appears) and story-level (this story only). Each group shows attached books as removable tags with an add button. The story-level group shows an empty state when nothing is attached.

3. **Memo.** A multiline private notebook for the user.

4. **Author’s note.** Multiline text, an insertion depth number input, and a small help tooltip. It must look clearly different from the memo.

5. **Regex scripts.** Total active count, then collapsible Global and Character groups, each showing active and total counts. Character scripts belong to cast members and are labeled with the character’s name. Compact rows with a drag handle (reorder), name, on/off toggle, edit, and delete. A button adds a script to a chosen cast character.

6. **Export.** A primary button with a format dropdown (SillyTavern-compatible JSONL, Markdown, plain text). Show what will be exported below the button along with a one-line description of the selected format.

7. **Delete story.** At the very bottom, with restrained destructive styling. A confirmation dialog is required.

### Other tabs

* Generation: model parameters and per-story overrides.

* Chapters: table of contents with title, summary, story time range, optional banner, and related scenes. Chapters collapse, expand, and jump to the narrative. When a chapter has a summary, the AI receives that summary plus only the chapter’s latest 5 to 10 entries (adjustable) instead of the whole chapter. Chapter summaries are separate from the episode summaries in Memory.

* Timeline and Branches: chronological events, an upcoming and unresolved filter (promises, appointments, ongoing events, objectives), and branches. See section 10.

* Cast: the story’s cast with portraits and key information. Add, remove, and reorder cast members, and see who is in the current scene.

* Memory: see section 12.

* Phone: this story’s phone (contacts, messages, calls) as a compact in-world device inside the sidebar. The Phone page in the left navigation is global.

* Context: see below.

* Assets: images and media of this story.

* World Information: activated lore, locations, and rules.

* Appearance: per-story visual options, including the game template (managed in Settings).

* Assistant: the meta assistant (section 11).

### Context

One tab combines the context inspector and prompt editing. It shows what will be sent to the AI for the next generation.

* Token usage: used tokens against the model’s context limit with a percentage, one segmented bar with a colored segment per part (base prompt, world information, memories, author’s note, chapter summaries, recent dialogue with its message count, and the reserved response space drawn striped), and a legend with each part’s token count. A caption names the preset the numbers are based on.

* Estimated cost: a compact card with input tokens and cost, maximum response tokens and cost, the model with its unit prices per million tokens, and the total as a range from minimum to maximum. Costs are labeled as estimates.

* Recent response cache: a collapsed row showing the average cache hit rate of the last few responses. Clicking it opens a detail view with one bar per recent response, split into tokens read from the cache and tokens newly computed, a legend, and the latest response’s input, cached, and newly computed token counts.

* Prompt editing: the prompt as an ordered list of blocks with token counts. Blocks from the preset can be edited, toggled, and reordered. These edits change the original preset and apply to every story that uses it, so show how many stories use the preset and ask for confirmation before saving. Blocks the app selects automatically (world information, memories, summaries, recent dialogue) are read-only previews of what was chosen for the latest generation, each linking to its source.

## 9. Navigation rules

* The left sidebar handles navigation and story switching. The main area shows the selected page or active story. The right sidebar shows context for the current page.

* Persona management and settings live only at the bottom of the left sidebar.

* Show structure with spacing and typography instead of extra divider lines.

## 10. Shared timeline, branches, and phone

All channels share one fictional timeline. A message can arrange a meeting that later happens as an in-person scene. Transitions between channels must be visible, but must not look like separate chat histories.

* Timeline view: fictional date and time (clearly different from real-world timestamps), event type, participants, channel, status, and a link to the original entry. A filter shows upcoming and unresolved items (promises, appointments, ongoing events, objectives); there is no separate events tab.

* Branches: create an alternative from an earlier entry, list branches, switch between them, show which one is active, and return to the main storyline. Avoid version-control jargon. Branches live inside the story, not in the left sidebar list.

* Phone interface: an in-world device with contacts, direct and group messages, calls, notifications, scheduled events, and character-initiated messages. It may have its own visual skin but keeps the app’s design language. Moving between the phone and the narrative should feel natural. The Phone page in the left navigation is global and covers every story; inside a story, that story’s phone appears as the Phone tab in the right sidebar.

## 11. Meta assistant

An optional assistant that operates outside the fiction (Assistant tab in the overflow menu). It can summarize the story, explain past events, find forgotten details, review relationships, list unresolved events, and link to scenes. It must look different from fictional characters, and its replies are never canonical story events.

## 12. Memory

Memory must be understandable to non-technical users and automatic by default. Views: recent context, episode summaries, important memories, character-specific knowledge, relationships, and recalled information. Promises, appointments, and ongoing events live in the Timeline. Each entry can show its content, the characters who know it, its source, fictional time, category, and a link to the original entry. Make it obvious that different characters know different things. The AI writes all characters as one narrator, so knowledge separation is best effort and depends on the AI model; the interface labels who knows what but never promises strict isolation. The basic view never mentions embeddings, vector databases, or prompt engineering.

## 13. Other pages

* **Home**: a personal bookshelf with continue reading, recent stories, favorite characters, recent interactions, upcoming fictional events, and quick access. No statistics. The Stories page is the full library of all stories (covers, search, filters); the left sidebar lists only recent ones.

* **Character library**: a portrait card grid with name, short description, tags, and favorite marker, plus search, sort, filter, a compact create button, and an Add to story cast action. Search and create form one toolbar. No wide horizontal cards. **Character detail**: the character name as the main heading, with portrait, description, personality, background, relationships, stories, world information, assets, interaction history, and edit controls.

* **Asset and document library**: a gallery grid with preview, search, filters, folders, and context actions, plus a Markdown viewer and editor (read mode, edit mode, file navigation, search, metadata, basic formatting). It should feel like a creative collection, not a file manager.

* **World information**: categories (locations, characters, organizations, items, historical events, rules, lore), search, tags, and contextual editing. Easy to browse without deep nesting.

* **Game**: a separate page (not a mode toggle inside the story workspace) that presents a story in a game-style layout chosen from a template: background image, character illustrations, a text box for narration and dialogue, interactive choices, and optional panels for inventory, character status, objectives, map, and game events, filled by the backend’s game-mode engine that interprets the story text (panels without data show an empty state). Templates may use fully custom layouts and are not forced into the chat-style view.

* **Settings**: a contextual settings sidebar with appearance and themes, typography and layout, API profiles, prompt presets, game templates, memory behavior, generation defaults, storage and backup, accessibility, and advanced options. Game templates: browse, preview, create, edit, and delete the layouts and visual styles used on the Game page. Each story picks its template in its Appearance tab. API profiles: add, edit, and delete provider connections and API keys (keys are masked by default). Prompt presets: create, edit, duplicate, and delete the presets stories can use. Group the categories under a few labels so the sidebar stays short. Default selections here are copied into a new story, which stays independent afterward; prompt presets are shared, not copied. Do not repeat the category name as multiple large headings.

## 14. Generation and background tasks

Show these states: waiting, streaming, background generation, memory processing, completed, interrupted, failed, cancelled. A lightweight task center lets users inspect, cancel, or retry tasks. Users can navigate between pages while tasks run, and the whole app is never blocked during generation.

## 15. Architecture note

The real app uses Tauri, Svelte, Vite, pure CSS, PixiJS for games, a Rust backend, and SQLite. The prototype is a single interactive HTML file with CSS variables and one mock data object that could later be replaced by backend calls. The backend owns narrative state, the timeline, memory, character knowledge tracking, prompt construction, branching, the game-mode engine, and background tasks. The frontend only renders state, handles navigation and temporary UI state, collects input, and shows progress. The backend’s game-mode engine interprets the story text to produce game panels (inventory, status, objectives, map); it only derives display data, and the story text stays the source of truth. Do not write a frontend narrative engine.

## 16. Prototype checklist

Reusable components: sidebars, icon buttons, search fields, tabs, dropdowns, toggles, character and story cards, narrative entries, chapter headers, timeline entries, memory cards, context menus, dialogs, drawers, tooltips, toasts, task indicators, Markdown content, and empty, loading, and error states.

Demonstrate: sidebar toggle and resize, horizontal tab switching and overflow, dropdowns, setting locks, collapsible regex groups and script reordering, story switching, chapter navigation, phone and narrative switching, character browsing and search, memory inspection, image preview, Markdown reading and editing, branch creation and switching, simulated AI generation, and light and dark themes.

Include empty, loading, error, and populated states.

The visual experience should be quiet enough for everyday use and expressive enough to make fictional worlds feel alive. Prioritize immersion, consistency, user ownership, readability, and exploration.