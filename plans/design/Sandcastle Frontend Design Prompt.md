# Sandcastle Frontend Design Prompt

Build a high-fidelity, interactive HTML prototype of Sandcastle, a local-first AI storytelling and roleplay app for desktop (Windows) and mobile (Android). Use realistic fictional characters and mock data. The result must look and behave like a real application. Do not put explanatory annotations, design rationale, slogans, or presentation labels anywhere in the interface.

This is a new visual design. Start from a blank page: do not reuse or imitate the look, colors, type sizes, spacing, or token values of any earlier Sandcastle prototype. This document fixes what exists, where it is, and how it behaves. How it looks is yours to design, within section 4.

Use English for interface labels and sample content. The real app ships in Korean and English, so leave room for Korean text and use the terms in section 17.

## 1. Build order

Work in phases. If output length or time is limited, finish phase 1 completely before starting phase 2.

* Phase 1: app shell with both sidebars, story workspace, right sidebar (Overview, Contents, Cast, Memory, Context), light and dark themes.

* Phase 2: mobile story workspace, Phone (page and tab), Home, Stories, Characters, Branches, Status, Pictures, and Theme tabs.

* Phase 3: Library, Settings, theme editor, image cards, conversation search, separate Game page.

## 2. Product and terms

Sandcastle is built around stories, characters, and one shared narrative timeline, not isolated chat rooms. Characters live in one continuous time, and what matters most is that they remember. The core experience is exploring a living world, not exchanging messages with a chatbot.

* Story: one ongoing narrative with its cast, chapters, memories, world info, and branches. A one-on-one chat is simply a story with a cast of one.

* Cast: the characters taking part in a story. A story can have several, or none: without a cast, a narrator tells the story. Characters can be added or removed at any time. When adding one, the user can choose that they know the story so far. This matters on the phone, where people know only what they lived through.

* Host card: a card that holds a whole world instead of one person. It has its own cast, and it also carries the world info, regexes, preset, status panels, and openings that belong to that world. A story started from it has everything in place at once. The host writes the replies and is not a person in the story: it has no phone and remembers nothing itself. Each cast member is a separate person with their own memories. A card becomes a host as soon as it has a cast; there is no switch for it.

* Persona: the user’s own in-story identity (avatar and name).

* Narration: who tells the story, chosen per story. It is a way of writing only: the characters themselves (the default with a cast), an all-knowing narrator (the default without one), third person limited, third person observer, or first person. The last three follow one chosen person.

* Who knows what: in the story, the AI is the author. It reads everything in the story, and what each character lets on is up to its writing. On the phone, a person knows only what they lived through themselves.

* World info: a named book of lore entries attached to a character or a story.

* Channel: how an event happens (in person, direct message, group chat, phone call, feed post).

* Everyday phone: the persona’s own phone outside every story. See section 10.

## 3. Design direction

Combine the simplicity of Notion and Obsidian with a cozy, slightly playful indie personality. The interface is minimal but expressive, calm, content-focused, slightly kitschy without clutter, comfortable for long reading and writing, consistent across desktop and mobile, and customizable through themes. It must not resemble a corporate SaaS dashboard or a generic AI chatbot.

## 4. Visual system

Choose a new palette, typefaces, type scale, spacing scale, radii, and icon set that serve the direction above.

**Rules**

* Do not rely on borders or divider lines to separate regions. Build hierarchy with size, weight, spacing, and background.

* Accent colors are used sparingly and navigation stays neutral. No purple as the default accent, and no gradients in the app’s own interface.

* Avoid floating cards, pill-shaped buttons, and glass effects. Decoration must never compete with content. Occasional handwritten or sticker-like details are welcome.

* Narrative text must be set for comfortable long reading, in both Latin and Korean. Chapter titles use a serif display face.

* Icons are friendly and share one stroke weight. Use an icon instead of a label where it is widely understood: send is a paper plane, settings is a gear (never a sun), brightness is shown as sun, moon, and system icons.

* Controls are compact. Navigation and list rows are about 36px high on a phone and slightly lower on desktop. Page titles are modest in size.

**Themes**

* Define semantic CSS variables for surfaces, text, accent, interactive states (hover, active, focus, disabled), typography, spacing, radii, icon sizes, and component dimensions. Components use only these variables.

* Every theme names the same eight hues, each in a strong and a soft version: red, pink, orange, yellow, green, sky, blue, purple. Meanings such as danger, success, and moods are derived from them, so a new theme only has to change the hues, the grounds, and the text colors.

* Every theme has a light and a dark version with the same logic on every page. Include one messenger-like theme with chat bubbles, which disguise mode uses (section 13).

* Sizes are in rem, so that the whole interface follows the text size.

**Wording**

* Labels are short and use common words. Do not explain what is already visible, and do not write a hint for every empty state.

* Longer explanations sit behind a small “?” right beside the label. It opens a short note above the control.

## 5. Desktop layout

Three regions: left sidebar, main content, right sidebar.

* Each sidebar collapses independently and is resizable. When closed it disappears completely and the main area takes its space. No collapsed icon ribbon.

* Compact toggle buttons in the top bar of the main area reopen the sidebars (left toggle at the left end, right toggle at the right end).

* No permanent Sandcastle wordmark or app title. No redundant page titles or back buttons.

**Left sidebar** has three stacked regions:

1. Top: conversation search (also Ctrl+K), then page navigation: Home, Stories, Characters, Phone, Library. Compact items with an icon and a text label. The active page is clearly indicated, never with an accent color.

2. Middle, recent stories. It fills the remaining height, scrolls on its own, and stays available on every page. It has a filter button and a new story button beside its heading, pinned stories first, folders, and an active indicator. There is no search field here, because conversation search also finds story titles.

3. Bottom, anchored regardless of list length: the persona button (current avatar and name) and the settings button.

**Filter panel** of the story list: one line per setting (filter, character filter, group by, sort groups by, sort by with direction). Each line shows its current choice and opens its options in the same panel, however many there are. Long lists, such as characters, get a search field. Groups can be by character, persona, or folder.

**Story menu**, opened from the top bar and from each story in the list:

* open or close the story list, go to a page, new story

* search this story, reading mode

* rename, pin, choose a cover, put in a folder

* start again with the same setup (same cast, world info, regexes, preset, status panels, persona, narration, and theme, with none of the messages or memories), duplicate, branch from the last message, back to the original, list of branches

* tell the everyday phone (section 10)

* export, delete

On desktop, menus open right below the button that opened them, or at the pointer on right-click, and never run off the screen. On a phone, every menu opens as a bottom sheet instead (section 6).

## 6. Mobile layout

* Both sidebars become drawers with the same hierarchy. They open and close by swiping sideways as well as by button, and the system back button closes the most recently opened layer first.

* On phones and narrow windows the right sidebar takes the whole screen, because it holds a lot of information.

* Do not simply shrink the desktop layout. Keep generous reading space and a message composer that stays visible above the keyboard. Rows may be 36px high because they span the full width; stand-alone controls have touch targets of at least 44px.

* The button that jumps to the end of the story sits at the right edge, not in the middle.

* Panels with many options split them into tabs rather than one long scroll.

**Bottom sheets.** On a phone, every menu opens as a sheet that slides up from the bottom edge. There are no small floating menus on a phone. The same items appear as a menu on desktop. Among them:

* The story list in the left drawer: the menu of each story and folder, and the filter panel with its settings one per line. The sheet covers the whole screen width, not only the drawer, and the drawer stays open behind it.

* Top bar “…” menu: the story menu in a story, and on a character page everything about that character (edit, change picture, favorite, cover, export, delete). A phone has one “…” in the top bar, not a second one in the page.

* Message menu in the story, opened from its “…” button.

* Message menu in a phone room: copy, edit, redo the last reply, translate, read aloud, delete.

* The menu of a room and of a contact on the phone.

* Card and row menus: characters in the Characters grid and in the Cast tab, personas, memories, chapters, bookmarks, pictures, themes, models, and items in the Library.

* Sort and filter on Stories, Characters, and the Library. One button replaces the two on desktop and opens a single sheet with both: a title, reset (only while something is set) and close at the top, then a group of choices for sort and one for filter. Choices apply at once and the sheet stays open, so that several can be changed.

* Split buttons: the format list beside Export, and import beside Create.

* Add buttons that pick from a list, such as world info in Overview or emoticon packs.

* Quick reply options (hide the bar, settings).

* Actions for the current line on the Game page.

* Editing a phone profile (section 10). This one is a form, with cancel and save at the bottom.

How a sheet behaves:

* It spans the full width, with rounded top corners, a small handle, and a dimmed page behind it. It is as tall as its content, at most three quarters of the screen, and scrolls inside. It keeps clear of the system navigation bar.

* Rows are about 42px high with icon, label, and the current value or a check mark. Nested items unfold beneath their row, never beside it. Destructive items come last, set apart and in the danger color.

* Choosing an item closes it, except in filters and sorting. Pressing outside, swiping it down, and the system back button also close it.

* Where there is no text to select, such as a card, a list item, the quick reply button, or the line on the Game page, holding a finger down opens the same sheet as its “…” button. On messages, holding selects text.

* Dialogs that ask for confirmation or a name stay centered. The phone’s “+” drawer is not a sheet: it takes the place of the keyboard, dims nothing, and stays open beside the input (section 10).

## 7. Story workspace (center)

A chronological narrative that feels like a living novel. Entry types: user dialogue, character dialogue, narration, actions, scene transitions, images, story cards, interactive choices, chapter heads, story time markers, and one-line notes such as “now knows the story so far”. Narration and dialogue must look different. Several characters can speak in the same scene, also within one reply: each line of dialogue then has its speaker’s name and picture, and a picture for their mood when there is one. Reopening a story returns to where the reader left off.

**Messages**

* The profile picture stands in its own column. To the right of it are the name and, beneath the name, the text, indented past the picture and never running under it.

* Beside the name, above the text: when the message was really written, such as “13 days ago”. This differs clearly from the story time, which appears as a centered marker only where time has passed.

* Beneath the profile picture: the message number, such as #5, counted over the whole story and equal to the number in Contents.

* Optionally, about how many tokens the message has.

* Settings decide the look for every story: message style (follow the theme, plain text, full-width card, chat bubble), the profile shape for characters and for the persona (circle, rounded square, portrait, hidden), and whether time, number, and tokens are shown. Design all four message styles.

**Chapter head.** Centered, with generous space above:

1. A small, letterspaced line with the chapter number and the story date: “CHAPTER 03 · OCTOBER 12”.

2. The chapter title, large, in a serif face.

3. A wide, low picture across the text column with square corners, held by a slightly tilted strip of masking tape over its top edge. Without a picture of its own, the chapter shows a quiet drawn landscape: hills, a small house, a pale sun. Give it a dark version too.

**Phone conversations in the story.** Text messages are not repeated in the story. Whatever was said on the phone between two scenes becomes one quiet line for each room, such as “Exchanged 3 messages with Yuna”. Pressing it opens that room in the Phone tab. Calls and feed posts are shown the same way.

**Entry menu**: on a “…” button beside the name (always visible on touch screens, on hover otherwise) and on right-click anywhere on the message. A finger held down selects text instead. Items: copy, edit, bookmark, image card, memories used, branch from here, start a chapter here, translate, read aloud, draw the scene, delete. The last three media items appear only when turned on in Settings. Selecting text offers bookmark, image card, and copy; bookmarked words are highlighted.

**Composer**: compact, with multiline input, a “+” button, an optional target character chosen from the cast, and one send button with a dark paper-plane icon. The model is not shown here because the right sidebar manages it. With empty input the send button asks the AI to continue the story, and with text it sends the text. While the AI writes, it becomes stop.

* The “+” menu: attach picture, write for me (drafts the user’s next words in the field), translate what I wrote, go back to what I wrote, continue the last reply, try the last reply again, show or hide quick replies, select several messages, add a character.

* Quick replies are optional buttons above the input. Text that starts with “/” is a command, with a list of suggestions.

* What was typed stays in the field when a character writes first, when the user moves to another page, and after a restart.

**Reasoning.** What the AI thought before answering stands above its reply as one quiet line, never as part of the story. While it thinks, the line is open and the text runs in it, small and muted. When the answer begins it folds by itself into “Thought for 12 seconds”, and pressing it opens it again. If the reply ended while still thinking, the message says so and offers to try again or to use the text as the reply.

**External media.** Pictures, sound, and video from the web are not loaded unless allowed in Settings. Until then a small box in their place names the site and offers to show it once.

**Replies.** The last reply can be tried again, and earlier tries are kept: a small “2 / 3” control moves between them.

**Held and stopped replies.** If the story changed while a reply was being written, the reply is offered in a card with left-aligned text, use and discard buttons, and a close button. A stopped or interrupted reply keeps what was already written and offers to keep it, try again, or discard it.

**Story cards.** The AI can show an object from the story, such as a letter, key, receipt, or ticket, as a card inside the message, built from a few predefined parts (box, row, text, badge, bar, divider). Users can design their own cards in the Library.

**Choices**: when an AI message offers choices, they are shown as selectable items, and selecting one sends it as the user’s next turn. Afterward only the selected option stays visible. If that message becomes the last one again, for example because later messages were deleted or a branch ends there, all of its options are shown again. A message with choices that is not last and has no selection shows its options as read-only.

**Image card**: turns a message or selected words into a picture. A live preview with tabs for look, font, and words: ratio, design (none, quote, speech bubble, letter, subtitle, minimal), colors, background picture, font, text size, and words to hide or replace. The attribution line is the story title.

**Reading mode** hides the composer and editing.

## 8. Right sidebar

A horizontal icon tab bar sits at the top. Do not use a vertical icon rail. Tabs have tooltips and clear active states, and the bar stays visible while the content scrolls.

* When the tabs do not fit, the bar scrolls sideways: by wheel or trackpad on desktop, by swiping on a phone. There is no overflow menu. An icon cut off at the edge shows that there is more, and the chosen tab is always scrolled into view.

* On desktop, tabs can be dragged into another order, which is remembered. On a phone they cannot be moved, so that swiping only ever scrolls the bar.

* On a phone the chosen tab also shows its name, and the close button stays fixed beside the bar.

Tabs, in this order: Overview, Context, Contents, Memory, Branches, Pictures, Cast, Status, Theme, Phone. An Assistant tab may follow (section 11).

Design every tab as a compact inspector, not a dashboard: consistent input heights and corner radii, few cards, neutral colors for inactive controls. In rows with a label and a value, every action button sits at the right end, and labels, values, and buttons share one center line. Values belong to the story and are saved as they are typed; there are no save buttons and no lock icons.

### Overview (default tab)

1. **This story.** Two-column rows with the label on the left and the control on the right: API (add button), model (button that adds a model by name), preset (edit button), persona (manage button), told by, whom it follows (only for narrators limited to one person), time (button that changes the story clock), and writes first (switch, with a “?”). API, model, preset, and persona open a searchable picker. The selections are copied from the defaults when the story is created and are independent afterward. A preset is shared: editing it affects every story that uses it.

2. **Cast.** Small tags with the picture and name, a remove button, and an add button. In a story from a host card, the card’s name stands above them and opens its page. People added to the card later appear here by themselves. Someone removed here stays out of this story.

3. **World info.** Two labeled groups in the same tag style: books that come with the host card or a cast character (every story with them) and books of this story only. Tags have small text and a neutral color. Pressing a name opens the book in the Library.

4. **Memo.** A multiline private notebook with a default height. Its placeholder says that it never goes into the prompt.

5. **Author’s note.** Multiline text with a default height and a neutral background, and an insertion depth number with a small “?” right beside the word “Depth”.

6. **Regex scripts.** Total active count, then collapsible groups for global, each cast character, and this story. Compact rows with a drag handle, name, on/off toggle, edit, and delete.

7. **Export.** A full-width button with a format dropdown (SillyTavern-compatible JSONL, Markdown, plain text). Both halves of the split button are filled.

8. **Delete this story.** Full width at the very bottom, with a pale red background. A confirmation dialog is required.

### Context

What will be sent to the AI for the next reply.

* Token usage: used tokens against the model’s limit with a percentage, one segmented bar with a color per part (base prompt, world info, memories, author’s note, chapter summaries, recent dialogue, and reserved response space drawn striped), and a legend with each part’s token count.

* Estimated cost: input and maximum response with their costs, the model’s unit prices, and the total as a range. Beside the title, a small colored dot shows whether the cache works. Hovering or pressing it says why it does not, for example that the fixed beginning changed or that the cache expired.

* Recent reply cache: closed at first, showing only the average hit rate. Pressing it opens one bar per recent reply, split into read from cache and newly computed, a legend, and the last reply’s numbers.

* The prompt can be read in full, and the preset can be edited as an ordered list of blocks that can be toggled and reordered. Say that changes save themselves and apply to every story with this preset. Below the blocks is a folded group with the utility prompts (see Prompts in Settings).

### Contents

* A header with search, fold all, and show only bookmarks.

* Chapters collapse and expand, each with its picture beneath the title. Below are its messages, one line each with number and first words. Bookmarked words sit under their message. Pressing a line jumps to it. No times are shown.

* Chapters are made only from the entry menu. Do not put a new chapter button or an explanation here. Chapter summaries live in Memory.

### Memory

See section 12.

### Branches

A graph of the story and its branches: lines that split where a branch left, a circle and a name for each story, the current one marked, with number of entries and last activity. Pressing a name or circle opens that story, and pressing a fork jumps to the message where it split. No timeline of events here.

### Pictures

Images of this story: attached, drawn, and sent on the phone. A picture can become the story cover or a chapter picture.

### Cast

Portraits and key information. Add, remove, and reorder members. The first one answers first. In a story from a host card, each portrait also has a switch for whether that person is in the current scene. Whoever is not there does not know about it when they write on the phone.

### Status

Status panels designed in the Library (health, affection, inventory, and so on), and below them the story’s variables, which can be added and edited. A changed value links to the message that changed it.

### Theme

The theme of this story only, chosen from the same gallery as in Settings, and its text size, width, line spacing, and font. While the story is open, the whole app wears its theme.

### Phone

This story’s phone. See section 10.

## 9. Navigation rules

* The left sidebar handles navigation and story switching. The main area shows the selected page or active story. The right sidebar belongs to the open story.

* Persona management and settings live only at the bottom of the left sidebar.

* Going back always returns to the previous place, with its scroll position.

**Always expect a lot of data.** This app is used every day for years. Design every list, picker, and panel for a full one first, then for an empty one. Expect thousands of characters and pictures, hundreds of stories, hundreds of lorebooks with hundreds of entries each, a story with tens of thousands of messages and dozens of chapters, hundreds of memories per character, and rooms with years of messages.

* Every list that can grow has search, and where it helps, filters, sorting, and grouping. Choosing from many things uses a searchable picker, never a long dropdown or a wall of checkboxes.

* Lists load as they are scrolled and show placeholders of the final size, so that nothing jumps. They keep their position when the user comes back.

* Headings stay in view while their group scrolls, and groups can be folded. Show the total count, and how many match a search.

* Long stories and rooms can be entered anywhere: by chapter, by date, by search result, or at the end.

* Tags and chips wrap to a few lines at most, then fold into “+12”. Long names are cut with an ellipsis and shown whole in a tooltip. Badges stop at “99+”.

* Wherever many things can pile up, several can be selected and moved, exported, or deleted at once. Long work shows its progress and can be cancelled.

## 10. Phone, everyday phone, and branches

All channels of a story share one fictional timeline. A message can arrange a meeting that later happens as a scene.

**The phone** looks and works like a phone in the hand: a status bar, a home screen with a clock, date, and wallpaper, and app icons with unread badges. There is no dock. A bar at the bottom returns home. Apps: Messages, Contacts, Feed, Photos, Daily life, Settings. Every app looks like an app on a real phone, with its own header and lists, not like a page of Sandcastle.

* Never draw a device around it: no bezel, no rounded phone outline, no fixed phone size. The phone fills the space it is given.

* On a phone and in the right sidebar it is one column, with one screen at a time.

* On the Phone page on desktop it uses the whole main area, like the same system on a tablet. Messages, Contacts, and Settings show their list and the open room, profile, or page side by side. The home screen spreads its icons over the wide wallpaper. Lines of text and bubbles keep a comfortable width. It narrows back to one column step by step as the window shrinks.

* Messages: rooms with one person or a group, newest first, pinned rooms on top.

* A room’s header: back, picture and name (pressing them opens the profile), search, mute, call, and a menu (invite or remove people, peek, where the AI writes both sides, redo the last reply, wallpaper, capture as a picture, pin, first messages and schedule, delete room).

* Profile: a full-screen page for each contact and for the persona, opened from Contacts, from a room’s header, and from a face in a room. A background picture fills it. At the top are close, let the AI decorate it, change the background, and edit. Above the middle are small widgets, shown only when filled: a profile song (cover, title, artist, like, play) and a handwritten-looking note. Below them are a large portrait, the name, the status message, and what the person is doing now according to their schedule. At the bottom are three actions: message, edit profile, and let the AI decorate it.

* Editing a profile opens a bottom sheet with status message, note, song title and artist, and background (a gallery of earlier backgrounds, choose a picture, back to the default). The sheet is at most about four fifths of the screen high. On desktop the same form opens beside the profile instead. The song is a title for show; no music file is attached.

* Letting the AI decorate a profile fills in the status message, note, and song in character. It runs only when pressed, shows that it is working, and never touches the background.

* The status message also appears beside the name in Contacts.

* Settings, an app on the home screen like on a real phone, with a list of pages:

  * Contacts: add a contact from all characters (searchable, several at once), hide or remove one. Removing a contact keeps the conversation until it is deleted on its own.

  * Wallpaper: home screen and default room background, from earlier pictures or a new one.

  * Design: light or dark, bubble style, colors, and icon style of the phone. It may differ from the app’s theme and stays inside the phone.

  * Personas: whose phone this is. Each persona has their own contacts, rooms, wallpaper, and design. The page lists every persona with the number of contacts and conversations and the size of their data. Opening one shows its contacts and conversation history, where rooms can be searched, opened, exported, and deleted one by one or several at once. Switching persona switches the whole phone.

* The input has a “+” that opens a drawer below it, in the place of the keyboard, with a grid of colored icon tiles: photo, emoticons, send money, schedule a message, write for me, get another reply, send without a reply, write as them, quick replies, meet in person. This drawer matters most on mobile; design it with care. Send without a reply and write as them stay on until turned off, and the input says so.

* Transfers, photos, emoticons, and finished calls have their own bubbles.

* A scheduled message waits above the input with send now and cancel.

* Calls: a full-screen call with the person’s picture, duration, spoken lines, typing or voice input, and hang up.

* Feed: posts, comments, and likes of the cast.

* Daily life: whether characters write first, how often, at most how many a day, quiet hours, and each character’s weekly schedule. Turning on writing first makes a schedule for everyone who has none.

**The story’s phone** is the Phone tab in the right sidebar. It has the same apps and screens in one column. Its contacts are the story’s cast, and more can be added.

**The everyday phone** is the Phone page in the left navigation. It belongs to the persona, stands outside every story, and follows the real time. Any character added to its contacts can be written to without starting a story. It also has a Memory app. “Meet and start a story” begins a new story that remembers these messages. In the other direction nothing happens by itself: “Tell the everyday phone” in the story menu passes on a short account of a story, and the user picks who remembers it.

**Branches**: create an alternative from an earlier entry, switch between branches, show which one is active, and return to the original. Avoid version-control jargon. Branches live inside the story, not in the left sidebar list.

## 11. Meta assistant

An optional assistant that operates outside the fiction. It can summarize the story, explain past events, find forgotten details, review relationships, and link to scenes. It must look different from fictional characters, and its replies are never story events.

## 12. Memory

Memory must be understandable to non-technical users. Keep the tab brief, with four parts: a button that gathers memories and says how many entries wait, chapter summaries, summaries, and memories.

* Cards show two lines and open when pressed. Each can show its content, story time, and a link to the original entry. An opened card also says who lived through it, since that decides who can bring it up on the phone. A memory can be marked as important, edited, or forgotten.

* What is shown is chosen in a small view menu: by kind and forgotten ones. The Memory app on the phone also chooses by person.

* A chapter summary can be written by hand or by the AI, edited, and switched off. Once the next chapter has begun, the AI receives the summary with only the last messages of that chapter.

* In the story, memories are one shared collection for the author, not sorted by who knows them. On the phone, make it obvious that different people know different things: a person never brings up what they did not live through.

* Memories follow the user to every device, with everything that was edited, pinned, or forgotten.

* Memory summaries can be switched off for the whole app. The tab then says so and offers to turn them on.

* Never mention embeddings, vector databases, or prompt engineering here.

## 13. Other pages

* **Home**: continue reading with cover and last lines, recent stories, and favorite characters. No statistics.

* **Stories**: a bookshelf grid. One toolbar with a wide search field, filter, sort, and a primary “New story” button with a plus icon. Each card has a cover on top (an uploaded picture or a simple drawn motif on a soft color), then the title in serif, two lines of the last scene, and when it was last read.

* **Characters**: a portrait card grid with name, short description, and tags, plus search, sort, filter, import, and create in one toolbar. The favorite and more buttons stand beside the name on each card.

* **Character page**, for reading: portrait, name as the main heading, about, openings to browse and start with, stories together, world info, and image assets. Buttons: continue, new story, edit. A story started from here begins with this character at once. **Editing** is a separate page with the card’s text fields, image assets, and world info. Personas have only the editing page.

* **Host card page**: the same page with a badge that tells it apart, the world’s description in place of a person’s, and tabs for cast, world info, regexes, status panels, and image assets. The cast is a grid of portraits like the Characters page, with search and several at once. Members can be added new, copied from a character, or taken from entries of a lorebook: pick the entries, then choose whether the originals are switched off, deleted, or kept. A member can also be copied out as a character of its own. Each member has a name, other names it is called by, a description, whether that description is always sent or only when the name comes up, and image assets.

* **New story**: started from a host card, it asks only for the persona and the opening, and shows in one line what comes along (“12 cast members, 2 books, 5 regexes”), which can be opened and changed for this story. Everyone in the cast is in the first scene unless changed. Started without a card, it asks for the cast.

* **Library**: one place for presets, world info, regexes, emoticons, status panels, story cards, quick replies, and pictures. A list of kinds, then items with import, create, duplicate, export, and delete, and an editor for each kind. World info has no page of its own. Pictures shows every image in the app, with search by name and filters (people, emoticons, covers and banners, others).

* **Conversation search**: finds words in every story, story titles, and phone messages, and jumps to the exact place.

* **Game**: a separate page that presents a story in a game-style layout chosen from a template: background image, character illustrations, a text box, choices, and optional panels for inventory, status, objectives, and map. Panels without data show an empty state. Templates may use fully custom layouts. Each story picks its template in its Theme tab.

### Settings

A list of sections on the left with search and a few group labels, and the chosen section beside it. On a phone, the list and the section are separate screens. Each feature has its own section, and the instructions the app sends to the AI for a feature (utility prompts) are edited in that feature’s section, folded until opened. An emptied prompt returns to its default. Do not put reset buttons at the bottom of a section. Input fields stand out from the panel they lie on, and text areas have a default height.

* App

  * General: language (dropdown), disguise mode with its theme and the notification title and text, app version, diagnostics.

  * Theme: brightness as icons, text size, width, line spacing, fonts, and at the very bottom the theme gallery. Gallery cards preview each theme in its own colors and can be duplicated, exported, and deleted; themes can be imported and created. Editing a theme opens its own page with a live preview.

  * Notifications: receive notifications (one switch, no list of kinds), sound, turn off during quiet hours, test notification.

* Stories

  * Chat: message look with a live preview (section 7), reasoning (fold when done, always closed, hidden), external media (switch, off at first, with a “?” that says the site can see the IP address and time, and that the address itself is written by the AI), translation, story cards and choices, writing and narrator prompts.

  * Memory: memory summaries, number of messages sent whole for each summarized chapter (5 to 10), memory prompts.

  * Phone: prompts for writing first, schedules, calls, transfers, emoticons, and profiles.

  * Variables: the prompt that lets the AI read and change variables.

  * Speech: on or off, provider, model, voice.

  * Pictures: on or off, provider, model, size, style, things to leave out, prompt.

  * Game templates: browse, preview, create, edit, and delete.

* AI

  * Providers: connections, keys (masked), models, and prices. Each model has a reasoning format: automatic, or typed in as the text it starts with and the text it ends with. The add button stands beside the section title, so it is in reach however long the list is.

  * Prompts: presets that can be created, imported, edited, duplicated, exported, and deleted. Each preset can also override the utility prompts for the stories that use it. They are listed by feature and folded. Each row shows a small label for where its text comes from (this preset, app settings, or default), and opening it shows the text that applies now as a placeholder to write over, with a button to take the override back. Prompts that are added to replies also have a switch for whether they are sent at all; prompts that are a task of their own, such as translation, have none. A switch for a feature that is off in the app is disabled and says so.

  * Budget: spending and limits.

* Manage

  * Sync: folder or Google Drive. Conflicts appear only when there are some.

  * Data: backup and restore, SillyTavern (below), trash, delete at once without the trash, erase everything.

**SillyTavern** in Data moves everything in or out at once. Single characters, presets, lorebooks, and regexes are still imported and exported where they live.

* Import: pick or drop a ZIP of a SillyTavern user folder, or a single character file with its images (.charx). It brings in characters with their images, personas, chats, lorebooks, presets, regexes, and quick replies. Chats become stories with that character. Nothing that is already here is changed or replaced, and importing the same file twice adds it twice, so say so before it starts.

* While it runs, show a progress bar with how many files are done. The rest of the app stays usable, and leaving the page does not stop it.

* When it is done, show a summary that stays until closed: how many characters, personas, chats, images, lorebooks, presets, regexes, and quick replies came in, each linking to where they are now. What could not be read is listed below, folded, one line per file with the reason, such as a chat whose character is missing. One bad file never stops the rest. Backgrounds have no place in the app and are counted there too.

* Export: everything as one ZIP laid out like a SillyTavern user folder, with the same progress and summary. Say what does not go along because SillyTavern has no place for it: memories, phone messages, and branches as a tree. On Android, the system asks where to save the file.

* Empty and error states: a ZIP that is not a SillyTavern folder says so and names what it looked for.

**Disguise mode** hides that this is a story app: the interface wears the messenger-like theme, or another the user picked, and notifications show the user’s own title and text instead of names and messages.

## 14. Generation and background tasks

Show these states: waiting, streaming, background generation, memory processing, completed, interrupted, failed, cancelled. A lightweight task center lets users inspect, cancel, or retry tasks. Users can navigate between pages while tasks run, and the whole app is never blocked during generation.

* Anything that costs money happens because the user pressed a button or turned on that very feature. There is no general “automatic calls” switch, no second consent inside a feature, and no automatic retry.

* Notices can be closed.

## 15. Architecture note

The real app uses Tauri, Svelte, Vite, pure CSS, PixiJS for games, a Rust backend, and SQLite. The prototype is a single interactive HTML file with CSS variables and one mock data object that could later be replaced by backend calls. The backend owns narrative state, the timeline, memory, character knowledge, prompt construction, branching, and background tasks. The frontend only renders state, handles navigation and temporary UI state, collects input, and shows progress. Do not write a frontend narrative engine.

## 16. Prototype checklist

Reusable components: sidebars, icon buttons, search fields, tabs, searchable pickers, dropdowns, toggles, character and story cards, narrative entries, chapter heads, phone lines, memory cards, context menus, dialogs, drawers, bottom sheets, tooltips, toasts, task indicators, and empty, loading, and error states.

Demonstrate: sidebar toggle, resize, and swipe, bottom sheets for menus and for sort and filter on mobile, tab switching, scrolling, and reordering, the filter panel, story switching, chapter navigation, the four message styles and profile shapes, opening a room from a line in the story, the phone on a wide and a narrow screen, the phone’s settings with several personas, the phone’s “+” drawer, a phone profile and its editing sheet, a call, bookmarks, image cards, memory inspection, branch creation and switching, simulated AI generation with stop and retry, a story with its own theme, disguise mode, and light and dark themes.

Include empty, loading, error, and populated states. The mock data also has one very full case for each main list: hundreds of characters, a long story with many chapters, a full contact list, and a room with a long history.

The visual experience should be quiet enough for everyday use and expressive enough to make fictional worlds feel alive. Prioritize immersion, consistency, user ownership, readability, and exploration.

## 17. Korean terms

Use these when the interface is shown in Korean.

| English | Korean | Not |
|---|---|---|
| Search | 검색 | 찾기 |
| Select | 선택 | 고르기 |
| Add | 추가 | 더하기 |
| Filter | 필터 | 묶기 |
| Schedule (of a character) | 스케줄 | 일과 |
| Writes first | 선톡 | 먼저 연락 |
| Disguise mode | 일코 모드 | 위장 알림 |
| Utility prompts | 유틸 프롬프트 | 안내문 |
| Emoticon (sent on the phone) | 이모티콘 | 스티커 |
| Image assets | 이미지 에셋 | 표정과 그림 |
| Write as them | 사칭 | {name}의 말로 쓰기 |
| Conflicts | 충돌 | 함께 고친 곳 |
| Turn off during quiet hours | 방해 금지 시간에 알림 끄기 | 조용한 시간 두기 |
| Test notification | 알림 테스트 | 시험 알림 보내기 |
| Host card | 진행자 카드 | 다인봇 |
| Start again with the same setup | 같은 설정으로 새로 시작 | |
| SillyTavern | 실리태번 | |
| Reasoning | 추론 | |
| External media | 외부 미디어 | |
| Let the AI decorate | AI로 꾸미기 | |
| Status message | 상태 메시지 | |
