import { createContext } from "svelte";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type {
	CatalogModelV1_Serialize as CatalogModel,
	EventRecordV1_Serialize as StoryEvent,
	ClockDriverV1 as ClockDriver,
	AppSettingsV1_Serialize as Settings,
	NotifySettingsV1_Serialize as Notify,
	PersonRecordV1_Serialize as Person,
	StoryRecordV1_Serialize as Story,
	SoloStoryTrashPreviewV1,
} from "$/lib/bindings";
import { DEFAULT_THEME } from "$/lib/design/themes";
import type { RemoteConnectionState, TaskTransport } from "$/lib/ipc/transport";
import { getStorageNamespace, namespacedKey } from "$/lib/storageNamespace";
import { createTaskStore } from "$/lib/taskStore.svelte";
import { t } from "$/i18n/index.svelte";
import { validDateFormat } from "$/ui/dateFormat.svelte";
import { showError, showInfo } from "$/ui/notices.svelte";
import { ask } from "$/ui/asking.svelte";
import { applyAppearance, MESSENGER, setOwnThemes } from "./appearance.svelte";
import { asPng, base64, moves, saveFile, saveWritten, shrink } from "./files";
import { createFonts } from "./fonts";
import { createLibrary } from "./library.svelte";
import { createFrame } from "./frame.svelte";
import { createGameLocal } from "./game.svelte";
import { createKeys } from "./keys.svelte";
import { createLayout } from "./layout.svelte";
import { assetsOf, dailyId, hiddenContactsOf, phoneProfileOf, type PhoneLook, type PhoneProfile, phoneLookOf, castOrderOf, CAUGHT_UP, fillNames, generationOf, greetingsOf, hostIdOf, hostTieOf, isDaily, isFromDaily, isSeen, isCopy, parse, tellingOf, type View } from "./people";
import { createImports } from "./imports.svelte";
import { createOutreach } from "./outreach.svelte";
import { createPictures } from "./pictures";
import { createMarks } from "./marks.svelte";
import { createCollection } from "./side/collection.svelte";
import { createAssistant } from "./side/assistant.svelte";
import { liveReadingOf } from "$/pages/story/places";
import { createProviders } from "./providers.svelte";
import { createRouter } from "./router.svelte";

import { createSpeech } from "./speech.svelte";
import { createMusic } from "./music.svelte";
import type { Theme } from "./themes";
import { createWrites } from "./writes";
import { createLater } from "./later.svelte";
import { createUnsent, draftKey, type Draft } from "./unsent.svelte";
import type { PictureScope } from "./pictures";

/** What the caller last saw of who may see what. A change since stops the call in the engine. */
export interface Fence {
	expectedVisibilityEpoch: string | null;
	expectedRestoreGeneration: string | null;
}
/** Who may see what, as an answer of the engine says it. */
interface Seen {
	visibilityEpoch?: string | null;
	restoreGeneration?: string | null;
}

export interface NewStory {
	title: string;
	personaId: string | null;
	cast: string[];
	/** The opening, and the ones to swipe to. */
	greeting: { characterId: string; body: string; others: string[] } | null;
	/** Lets the characters write to the persona unasked. */
	writesFirst?: boolean;
}

const LAST_STORY = "sandcastle.lastStory";
/** The backend takes 16 MB of one file. */
const MOST_MOVING = 12 * 1024 * 1024;
const REMOTE_LOCAL_UI_KEYS = new Set([
	"theme",
	"themePicture",
	"disguiseTheme",
	"textLook",
	"messageLook",
	"colorMode",
	"language",
	"dateFormat",
	"windowFrame",
	"appFontId",
	"textFontId",
	"monoFontId",
	"reasoning",
	"music",
]);

/** The only settings a remote device may change on its host. */
export const REMOTE_HOST_KEYS = new Set(["chapterRecent", "storyCards", "statusPlace", "noticePlace"]);

export function createApp(transport: TaskTransport) {
	const { commands } = transport;
	const lastStoryKey = namespacedKey(LAST_STORY);
	const viewedKey = namespacedKey("sandcastle.lastViewedStory");
	const remoteDateFormatKey = namespacedKey("sandcastle.dateFormat");
	const initialNamespace = getStorageNamespace();
	/** Whether what comes back late still belongs to this app and its storage. */
	const live = () => !disposed && getStorageNamespace() === initialNamespace;
	const initialVisibilityEpoch = transport.remoteInfo?.visibilityEpoch ?? null;
	/** Goes up whenever who may see what changes here: another persona, a story gone or back, a sync, a restore. */
	let personaEpoch = $state(0);
	let visibilityEpoch = $state<string | null>(initialVisibilityEpoch);
	let restoreGeneration = $state<string | null>(transport.remoteInfo?.restoreGeneration ?? null);
	let connectionState = $state<RemoteConnectionState>("connected");
	let disposed = false;
	/** Only the newest read of a list is shown; an answer overtaken on the way is dropped. */
	let storiesRead = 0;
	let castsRead = 0;
	let peopleRead = 0;
	/** Reads of stories in the order they were asked, and the newest one shown for each story. */
	let storyAsks = 0;
	const storyShown = new Map<string, number>();
	/** This device, which alone sends the waiting messages it wrote. */
	let deviceId: string | null = transport.remoteInfo?.hostDeviceId ?? null;
	const tasks = createTaskStore(transport, { onVisibility: epoch => void observe({ visibilityEpoch: epoch }) });
	if (initialVisibilityEpoch) tasks.advanceVisibilityEpoch(initialVisibilityEpoch);
	const router = createRouter();
	const layout = createLayout();
	const keys = createKeys();
	const frame = createFrame(transport.window);
	const providers = createProviders(commands);
	const pictures = createPictures(commands, () => personaEpoch);
	const agents = new SvelteMap<string, string>();
	const assistant = createAssistant(commands, tasks, { fence: () => fence(), isRemote: () => Boolean(transport.remote) });
	const imports = createImports(transport, () => Promise.all([load(), library.load()]));
	const library = createLibrary(commands, () => sealed(), imports.single);
	const fonts = createFonts(library, pictures);
	let settings = $state.raw<Settings | null>(null);
	let notify = $state.raw<Notify | null>(null);
	let stories = $state.raw<Story[]>([]);
	let people = $state.raw<Person[]>([]);
	let casts = $state.raw(new Map<string, string[]>());
	/** Who of a story is not in the scene now. */
	let absent = $state.raw(new Map<string, string[]>());
	let loaded = $state(false);
	let creating = $state(false);
	let searching = $state<string | null>(null);
	const unsent = createUnsent();
	const game = createGameLocal();
	const writes = createWrites(() => `${personaEpoch}:${visibilityEpoch ?? ""}`);
	/** What a draft was before something else wrote over it, by the room it belongs to. */
	const replaced = new SvelteMap<string, Draft>();
	const fence = (): Fence => ({ expectedVisibilityEpoch: visibilityEpoch, expectedRestoreGeneration: restoreGeneration });
	const marks = createMarks(commands, fence, () => ({ namespace: getStorageNamespace(), personaEpoch }));
	const collection = createCollection(transport, {
		fence,
		personaEpoch: () => personaEpoch,
		story: id => stories.find(s => s.id === id),
	});
	/** For calls that cannot go without knowing what was seen. */
	function sealed() {
		if (visibilityEpoch === null || restoreGeneration === null) throw new Error("STALE_VISIBILITY_EPOCH");
		return { expectedVisibilityEpoch: visibilityEpoch, expectedRestoreGeneration: restoreGeneration };
	}
	/** Lets go of everything read or kept for the view before. */
	function turnOver() {
		assistant.clear();
		personaEpoch++;
		writes.invalidate();
		pictures.forget();
		marks.turnOver();
		collection.turnOver();
		speech.forget();
		music.onTurnOver();
		storyDatabase = null;
		replaced.clear();
		unsent.prune(stories.map(s => s.id), restoreGeneration);
	}
	/** Takes in who may see what from an answer. True when that changed what may be shown. */
	function observe(seen: Seen, restoreEvent = false): boolean {
		let changed = false;
		const epoch = seen.visibilityEpoch;
		if (epoch && (visibilityEpoch === null || BigInt(epoch) > BigInt(visibilityEpoch))) {
			changed = visibilityEpoch !== null;
			visibilityEpoch = epoch;
			tasks.advanceVisibilityEpoch(epoch);
		}
		const generation = seen.restoreGeneration;
		let restored = false;
		if (generation && (restoreGeneration === null || BigInt(generation) > BigInt(restoreGeneration))) {
			restored = restoreEvent || restoreGeneration !== null;
			changed ||= restored;
			restoreGeneration = generation;
		}
		if (changed) {
			turnOver();
			void readStories();
		}
		if (restored) void readPeople();
		return changed;
	}
	/** An answer asked under an older restore generation, even the first one learned, is read again. */
	function settlePeople(asked: number, generation: string | null, read: Person[]) {
		if (disposed || asked !== peopleRead) return;
		if (generation === restoreGeneration) people = read;
		else void readPeople();
	}
	/** People as they are after the newest restore; an answer read before it is dropped. */
	async function readPeople() {
		const asked = ++peopleRead;
		const generation = restoreGeneration;
		try {
			settlePeople(asked, generation, await commands.storyListPeopleV1(false));
		} catch {
			// What is shown stays until the next read.
		}
	}
	/** Stories as the engine shows them to the persona now. */
	async function readStories() {
		const asked = ++storiesRead;
		const ask = ++storyAsks;
		try {
			const list = await commands.storyListV1(false);
			if (disposed || asked !== storiesRead) return;
			observe(list[0] ?? {});
			if (asked !== storiesRead) return;
			stories = newest(list, ask);
		} catch {
			// What is shown stays until the next read.
		}
	}
	/** Goes up when an event was written from outside the page that shows the story. */
	let changes = $state(0);
	let previews = $state.raw(new Map<string, { at: string; text: string }>());
	let panel = $state("overview");
	/** Whose messages are open on the phone of the story. */
	let room = $state<{ story: string; channel: string } | null>(null);
	/** The entry of a story to show next. */
	let sought = $state.raw<{ story: string; seq: string; words: string; exact?: { uid: string; rev: string } } | null>(null);
	/** Whose own phone is shown. The default persona's until another is picked. */
	let holder = $state<string | null>(null);
	let lastStory = $state(localStorage.getItem(lastStoryKey));
	let viewedRevision = $state(0);
	let viewedWrites = 0;
	const viewerKey = () => `${viewedKey}:${encodeURIComponent(people.find(p => p.kind === "persona" && p.id === settings?.defaultPersonaId)?.id ?? people.find(p => p.kind === "persona")?.id ?? "")}`;

	let stopStoryEvents: (() => void) | undefined;
	let stopConnectionState: (() => void) | undefined;
	let lastConnectionState: RemoteConnectionState = "connected";

	function resyncRemote() {
		void tasks.resync();
		void readOwnMusic();
		void readStories();
		void readCasts();
		changes++;
	}

	if (transport.events.storyEvent) {
		void transport.events.storyEvent.listen(({ payload }) => {
			if (disposed) return;
			const turnedOver = observe({ visibilityEpoch: payload.visibilityEpoch, restoreGeneration: payload.restoreGeneration }, payload.kind === "restoreChanged");
			if (!turnedOver) {
				void readStories();
				void readCasts();
				changes++;
			}
		}).then(stop => {
			if (disposed) stop();
			else stopStoryEvents = stop;
		});
	}

	if (transport.events.connectionState) {
		void transport.events.connectionState.listen(next => {
			if (disposed) return;
			const previous = lastConnectionState;
			lastConnectionState = next;
			connectionState = next;
			if (previous !== "connected" && next === "connected") {
				resyncRemote();
			}
		}).then(stop => {
			if (disposed) stop();
			else stopConnectionState = stop;
		});
	}

	const recent = $derived(stories.filter(s => !isDaily(s) && !parentOf(s)).sort((a, b) => Number(BigInt(b.updatedAtMs) - BigInt(a.updatedAtMs))));

	/** A branch whose original was deleted stands on its own. */
	function parentOf(story: Story) {
		const parent = isCopy(story) ? undefined : stories.find(s => s.id === story.parentId);
		return parent && !isDaily(parent) ? parent : undefined;
	}
	function keepPerson(saved: Person) {
		peopleRead++;
		people = people.map(p => (p.id === saved.id ? saved : p));
	}
	function show(next: Settings) {
		if (frame.window) frame.show(next.windowFrame);
		settings = next;
		dress();
	}
	/** Disguise mode wears its own theme over the picked one. */
	function dress() {
		if (!settings) return;
		const disguised = notify?.disguiseMode;
		applyAppearance({ ...settings, disguised: !!disguised, theme: disguised ? settings.disguiseTheme : settings.theme, messages: disguised ? "theme" : settings.messageLook.style, speech: disguised ? "plain" : settings.messageLook.speech, names: disguised ? "plain" : settings.messageLook.names });
	}
	/** In the order the person gave them, then as they were added. */
	function castOf(id: string): string[] {
		const cast = casts.get(id) ?? [];
		const story = stories.find(s => s.id === id);
		const order = story ? castOrderOf(story) : [];
		if (!order.length) return cast;
		const place = (person: string) => (order.includes(person) ? order.indexOf(person) : order.length);
		return cast.toSorted((a, b) => place(a) - place(b));
	}
	const hereOf = (id: string) => {
		const [cast, gone] = [castOf(id), absent.get(id) ?? []];
		const here = cast.filter(person => !gone.includes(person));
		return here.length ? here : cast;
	};
	const hostCastOf = (id: string) => people.flatMap(p => { const tie = hostTieOf(p); return tie?.id === id ? [{ person: p, order: tie.order }] : []; }).sort((a, b) => a.order - b.order).map(c => c.person);
	async function readCasts() {
		const asked = ++castsRead;
		const read = await commands.storyCastsV1();
		if (disposed || asked !== castsRead) return;
		casts = new Map(read.map(c => [c.storyId, c.personIds]));
	}
	/** A whole list, except stories read again on their own since it was asked for. */
	function newest(list: Story[], ask: number): Story[] {
		return list.map(story => {
			if ((storyShown.get(story.id) ?? 0) > ask) return stories.find(s => s.id === story.id) ?? story;
			storyShown.set(story.id, ask);
			return story;
		});
	}
	/** The engine also notes in the story who was taken out of it. An answer overtaken by a newer read, or from before a restore, is dropped. */
	async function rereadStory(id: string) {
		const ask = ++storyAsks;
		const generation = restoreGeneration;
		const { story } = await commands.storyTimelinePageV1({ storyId: id, limit: 1 });
		if (disposed || generation !== restoreGeneration || (storyShown.get(id) ?? 0) > ask) return;
		const known = stories.find(s => s.id === id);
		if (known && BigInt(story.updatedAtMs) < BigInt(known.updatedAtMs)) return;
		storyShown.set(id, ask);
		stories = stories.map(s => (s.id === id ? story : s));
	}
	const dailies = new Map<string, Promise<Story | null>>();
	async function makeDaily(persona: string): Promise<Story | null> {
		try {
			const made = await commands.storyCreateV1({ id: dailyId(persona), title: t("phone.daily"), personaId: persona, clockDriver: "realtime", initialClockAtMs: String(Date.now()), metaJson: JSON.stringify({ daily: true, statusDisplays: [] }) });
			stories = [...stories, made];
			return made;
		} catch (error) {
			showError(t("error.create"), error);
			return null;
		}
	}
	const speech = createSpeech(
		commands,
		personId => {
			const media = settings?.media;
			const voice = personId && parse(people.find(p => p.id === personId)?.metaJson ?? "{}").voice;
			return [media?.speech, providers.get(media?.speech.profileId)?.defaultModel, voice || media?.voice];
		},
		{ epoch: () => personaEpoch, fence },
	);
	/** The story database the stories here belong to, which scopes the music this device picked for them. */
	let storyDatabase: Promise<string | null> | null = null;
	const music = createMusic({
		transport,
		settings: () => settings?.music ?? null,
		disguised: () => notify?.disguiseMode ?? false,
		audible: () => speech.audible,
		order: () => layout.player.order,
		fence,
		personaEpoch: () => personaEpoch,
		databaseId: storyId =>
			(storyDatabase ??= transport.remoteInfo
				? Promise.resolve(transport.remoteInfo.storyDatabaseId)
				: commands.storyTimelinePageV1({ storyId, limit: 1 }).then(
						page => page.databaseId,
						() => (storyDatabase = null),
					)),
	});
	/** Music settings belong to this device, even when the rest comes from a host. */
	async function readOwnMusic() {
		if (!transport.remote) return;
		try {
			const own = await commands.musicSettingsGetV1();
			if (!disposed && settings) show({ ...settings, music: own });
		} catch {
			// The host's copy stays until the next read.
		}
	}
	async function load() {
		try {
			void commands.syncGetStatusV1().then(
				status => void (deviceId = status.deviceId),
				() => {}, // Without sync this device is the only one.
			);
			const [storiesAsked, castsAsked, peopleAsked, ask] = [++storiesRead, ++castsRead, ++peopleRead, ++storyAsks];
			const generation = restoreGeneration;
			const [saved, ownMusic, notices, ...lists] = await Promise.all([
				commands.appSettingsGetV1(),
				transport.remote ? commands.musicSettingsGetV1().catch(() => null) : null,
				commands.notifyGetSettingsV1(),
				commands.storyListV1(false),
				commands.storyListPeopleV1(false),
				commands.storyCastsV1(),
				providers.load(),
			]);
			if (disposed) return;
			const peopleGeneration = generation === restoreGeneration ? (lists[0][0]?.restoreGeneration || generation) : generation;
			observe(lists[0][0] ?? {});
			if (storiesAsked === storiesRead) stories = newest(lists[0], ask);
			settlePeople(peopleAsked, peopleGeneration, lists[1]);
			if (castsAsked === castsRead) casts = new Map(lists[2].map(c => [c.storyId, c.personIds]));
			notify = notices;
			const localFormat = transport.remote ? localStorage.getItem(remoteDateFormatKey) : null;
			show({ ...saved, ...(ownMusic ? { music: ownMusic } : {}), ...(localFormat !== null && validDateFormat(localFormat) ? { dateFormat: localFormat } : {}) });
			void fonts.apply(saved);
			void library.load().then(() => live() && setOwnThemes(library.all("theme")), () => {});
			loaded = true;
			unsent.prune(stories.map(s => s.id), restoreGeneration);
		} catch (error) {
			showError(t("error.load"), error);
		}
	}

	const app = {
		transport,
		commands,
		tasks,
		router,
		layout,
		keys,
		frame,
		providers,
		pictures,
		library,
		marks,
		collection,
		speech,
		music,
		game,
		/** Whether stories may be played as games now. Disguise mode comes before it. */
		get playable() {
			return (settings?.gameEnabled ?? false) && !(notify?.disguiseMode ?? false);
		},
		/** Whether the page of a story shows it as a game. */
		plays(id: string) {
			return this.playable && game.viewOf(id) === "game";
		},
		/** Goes up whenever who may see what changes. Answers asked for before are not shown. */
		get personaEpoch() {
			return personaEpoch;
		},
		get visibilityEpoch() {
			return visibilityEpoch;
		},
		get restoreGeneration() {
			return restoreGeneration;
		},
		get deviceId() {
			return deviceId;
		},
		/** What was last seen of who may see what, for calls that the engine stops when it changed. */
		fence,
		sealed,
		/** Takes in who may see what from an answer of the engine. */
		observeVisibility: observe,
		/** Who may see what changed here. What was read for the view before is let go, then read again. */
		async visibilityChanged() {
			turnOver();
			await readStories();
		},
		/** Where what is typed in a room is kept, as the persona of now sees it. */
		draftKey(storyId: string, channel = "scene", audience: string[] = []) {
			return draftKey({ storyId, channel, personaId: stories.find(s => s.id === storyId)?.personaId ?? null, audience: channel === "scene" ? [] : audience, restoreGeneration });
		},
		/** A draft that holds what only one room knows goes elsewhere only when the person says so. It stays only words. */
		async releasePrivate(key: string, channel: string): Promise<boolean> {
			const held = unsent.draft(key);
			if (!held.privateDraft || held.privateSourceChannel === channel) return true;
			const yes = await ask({ kind: "confirm", title: t("compose.privateTitle"), body: t("compose.privateBody", { room: held.privateSourceChannel ?? "" }), yes: t("compose.privateYes"), no: t("common.cancel") });
			if (yes === null) return false;
			unsent.release(key);
			return true;
		},
		/** Asks the scripts of a story about words before they go out. False when they may not go. */
		async beforeSend(storyId: string, channel: string, body: string, key: string): Promise<boolean> {
			const since = personaEpoch;
			try {
				const verdict = await commands.userScriptBeforeSendV1({ storyId, channel, body, ...sealed() });
				if (since !== personaEpoch) return false;
				for (const notice of verdict.notices) showInfo(notice);
				if (verdict.decision === "cancel_send") {
					showInfo(verdict.cancelReason || t("compose.cancelled"));
					return false;
				}
				if (verdict.decision === "draft") {
					this.write(key, verdict.draftText ?? "", { literalDraft: true });
					return false;
				}
				return true;
			} catch (error) {
				showError(t("error.send"), error);
				return false;
			}
		},
		get settings() {
			return settings;
		},
		get notify() {
			return notify;
		},
		async changeNotify(patch: Partial<Notify>) {
			if (!notify) return false;
			const before = notify;
			notify = { ...notify, ...patch };
			dress();
			try {
				notify = await commands.notifySetSettingsV1(notify);
				return true;
			} catch (error) {
				notify = before;
				dress();
				showError(t("error.save"), error);
				return false;
			}
		},
		/** Newest first, without branches: those live inside their story. */
		get stories() {
			return recent;
		},
		get people() {
			return people;
		},
		get loaded() {
			return loaded;
		},
		load,
		/** The recent-search marker is device-local and fenced by viewer and story readership. */
	get lastViewedStory(): string | null {
		void viewedRevision;
		if (!live() || !loaded || !notify || notify.disguiseMode || connectionState !== "connected") return null;
		try {
			const saved = JSON.parse(localStorage.getItem(viewerKey()) ?? "null");
			if (!saved || saved.visibilityEpoch !== visibilityEpoch || saved.restoreGeneration !== restoreGeneration) return null;
			const story = recent.find(s => s.id === saved.id);
			return story && this.readerOf(story.id) === saved.reader ? story.id : null;
		} catch { return null; }
	},
	recordViewed(id: string) {
		if (!live() || !loaded || !notify || notify.disguiseMode || connectionState !== "connected") return;
		const main = this.mainStory(id);
		if (!main || !recent.some(s => s.id === main.id)) return;
		const reader = this.readerOf(id);
		const saved = reader === this.readerOf(main.id) ? JSON.stringify({ id: main.id, reader, visibilityEpoch, restoreGeneration }) : null;
		try {
			const key = viewerKey();
			if (localStorage.getItem(key) === saved) return;
			if (saved === null) localStorage.removeItem(key); else localStorage.setItem(key, saved);
			viewedRevision = ++viewedWrites;
		} catch { /* A private or unavailable local store must not block reading. */ }
	},
	get lastStory() {
			return lastStory;
		},
		/** Remembers which story was read last on this device. */
		visit(id: string) {
			const main = this.mainStory(id);
			if (!main || main.id === lastStory) return;
			lastStory = main.id;
			localStorage.setItem(lastStoryKey, main.id);
		},
		branchesOf: (id: string) => stories.filter(s => parentOf(s)?.id === id),
		parentOf,
		hasBranches: (id: string) => stories.some(s => parentOf(s)?.id === id),
		preview: (id: string) => previews.get(id)?.text ?? "",
		/** Fetches the last words of stories that changed since they were last shown. */
		loadPreviews(shown: Story[]) {
			const stale = shown.filter(s => previews.get(s.id)?.at !== s.updatedAtMs);
			if (!stale.length) return;
			commands.storyPreviewsV1(stale.map(s => s.id).slice(0, 500)).then(
				found => {
					const at = new Map(stale.map(s => [s.id, s.updatedAtMs]));
					previews = new Map([...previews, ...found.map(p => [p.storyId, { at: at.get(p.storyId) ?? "", text: p.text }] as const)]);
				},
				() => {}, // A card without its last words is still a card.
			);
		},
		get everyStory() {
			return stories;
		},
		/** The story to search first, or "" for all of them. Null while nothing is searched. */
		get searching() {
			return searching;
		},
		search: (story = "") => void (searching = story),
		endSearch: () => void (searching = null),
		get creating() {
			return creating;
		},
		newStory: () => void (creating = true),
		endNewStory: () => void (creating = false),
		/** Whether an event is for the reader of a story. */
		sees(id: string, event: StoryEvent) {
			const story = stories.find(s => s.id === id);
			return isSeen(event, story?.personaId ?? null, story && isFromDaily(story) ? castOf(id) : undefined);
		},
		get phoneHolder() {
			return people.find(p => p.id === holder && p.kind === "persona") ?? this.persona;
		},
		holdPhone: (persona: string) => void (holder = persona),
		dailyOf: (persona: string | null | undefined) => stories.find(s => isDaily(s) && s.personaId === persona),
		/** The phone of a persona outside every story. Made when it is first needed, and follows the real time. */
		ensureDaily(persona: string): Promise<Story | null> {
			const known = this.dailyOf(persona);
			if (known) return Promise.resolve(known);
			const making = dailies.get(persona) ?? makeDaily(persona).finally(() => dailies.delete(persona));
			dailies.set(persona, making);
			return making;
		},

		/** Who can be written to on the phone of a story. */
		contactsOf(id: string): string[] {
			const story = stories.find(s => s.id === id);
			const hidden = story && isDaily(story) ? hiddenContactsOf(story) : [];
			return castOf(id).filter(person => !hidden.includes(person));
		},
		async addContacts(id: string, who: string[]) {
			for (const person of who) if (!castOf(id).includes(person)) await this.addCast(id, person);
			const hidden = hiddenContactsOf(this.story(id) ?? { metaJson: "{}" });
			if (hidden.some(person => who.includes(person))) await this.patchStoryMeta(id, { contacts: { hidden: hidden.filter(person => !who.includes(person)) } });
		},
		/** Off the list. They stay in the story behind it, where the earlier talks are. */
		async removeContact(id: string, person: string) {
			const hidden = hiddenContactsOf(this.story(id) ?? { metaJson: "{}" });
			await this.patchStoryMeta(id, { contacts: { hidden: [...new Set([...hidden, person])] } });
		},
		/** The look belongs to the persona, so all of their phones wear it. */
		phoneLook: (persona: string | null) => phoneLookOf(stories.find(s => isDaily(s) && s.personaId === persona)),
		async changePhoneLook(persona: string, change: Partial<PhoneLook>) {
			const daily = await this.ensureDaily(persona);
			if (daily) await this.patchStoryMeta(daily.id, { phoneLook: { ...this.phoneLook(persona), ...change } });
		},
		async savePhoneProfile(id: string, personId: string, change: Partial<PhoneProfile>) {
			const [story, person] = [this.story(id), people.find(p => p.id === personId)];
			if (!story || !person) return;
			const next = { ...phoneProfileOf(story, person), ...change };
			if (isDaily(story)) return this.savePerson(personId, { metaJson: JSON.stringify({ ...parse(person.metaJson), phoneProfile: next }) });
			const { phoneProfiles } = parse(story.metaJson);
			await this.patchStoryMeta(id, { phoneProfiles: { ...(typeof phoneProfiles === "object" ? phoneProfiles : null), [personId]: next } });
		},
		/** One call. Fills in the words and leaves the picture alone. */
		async decorateProfile(id: string, personId: string) {
			const choice = this.generation(id);
			if (!choice) return showInfo(t("story.noProvider"));
			try {
				const words = await commands.phoneProfileGenerateV1(id, personId, choice.profile.id, choice.model);
				const [story, person] = [this.story(id), people.find(p => p.id === personId)];
				if (!story || !person) return;
				const { status, note, song } = phoneProfileOf(story, person);
				const newSong = words.songTitle ? { title: words.songTitle, artist: words.songArtist ?? "" } : song;
				await this.savePhoneProfile(id, personId, { status: words.status ?? status, note: words.note ?? note, song: newSong });
			} catch (error) {
				showError(t("error.profile"), error);
			}
		},
		/** One call. Asks contacts to write new posts, comments, and likes on the feed. */
		async refreshFeed(id: string) {
			if (!this.contactsOf(id).length) return showInfo(t("feed.noContacts"));
			const choice = this.generation(id);
			if (!choice) return showInfo(t("story.noProvider"));
			try {
				const { expectedVisibilityEpoch, expectedRestoreGeneration } = fence();
				const added = await commands.phoneFeedRefreshV1(id, choice.profile.id, choice.model, expectedVisibilityEpoch, expectedRestoreGeneration);
				await rereadStory(id);
				changes++;
				return added;
			} catch (error) {
				showError(t("error.feed"), error);
				return null;
			}
		},
		/** Takes whole rooms away, with what was about to be said in them. */
		async clearRooms(id: string, channels: string[]) {
			const scopes = channels.map(channel => `story:${id}:${channel}`);
			for (const task of tasks.snapshot?.tasks ?? []) if (scopes.includes(task.scopeKey ?? "") && (task.status === "pending" || task.status === "running")) await tasks.cancel(task.id, task.version);
			try {
				const { expectedVisibilityEpoch, expectedRestoreGeneration } = fence();
				await commands.threadClearV1(id, channels, expectedVisibilityEpoch, expectedRestoreGeneration);
				for (const channel of channels) unsent.forget(id, channel);
				await rereadStory(id);
				changes++;
				return true;
			} catch (error) {
				showError(t("error.delete"), error);
				return false;
			}
		},
		async exportRoom(id: string, channel: string, format: "txt" | "md" | "jsonl") {
			try {
				const file = await commands.threadExportV1(id, channel, format);
				await saveFile(file.fileName, new Blob([Uint8Array.from(atob(file.payloadBase64), c => c.charCodeAt(0))], { type: file.mimeType }));
			} catch (error) {
				showError(t("error.export"), error);
			}
		},
		/** Opens a room on the phone it belongs to. */
		openPhone(story: string, channel: string | null) {
			const persona = stories.find(s => s.id === story)?.personaId;
			if (persona) holder = persona;
			room = channel && channel !== "scene" ? { story, channel } : null;
			router.go({ page: "phone" });
		},
		/** The room with one person on the own phone, made when there is none. */
		async writeTo(person: string) {
			const persona = this.phoneHolder;
			const daily = persona && (await this.ensureDaily(persona.id));
			if (!daily) return showInfo(t("phone.needsPersona"));
			try {
				const known = (await commands.surfaceListThreadsV1(daily.id, persona.id)).find(x => x.surfaceKind === "dm" && x.participantIds.includes(person));
				await this.addContacts(daily.id, [person]);
				const thread = known ?? (await commands.surfaceUpsertThreadV1({ storyId: daily.id, channel: "dm:new", surfaceKind: "dm", title: people.find(p => p.id === person)?.name ?? "", participantIds: [persona.id, person], muted: false, ...sealed() }));
				this.openPhone(daily.id, thread.channel);
			} catch (error) {
				showError(t("error.create"), error);
			}
		},
		/** Goes from a talk on the own phone into a new story, which remembers the talk. */
		async meetFrom(daily: Story, channel: string, others: string[], place: string, note: string) {
			try {
				const names = others.map(id => people.find(p => p.id === id)?.name).filter(Boolean).join(", ");
				const made = await commands.storyForkV1({ parentStoryId: daily.id, forkSeq: null, title: place || names });
				const profile = providers.get(settings?.defaultProfileId) ?? providers.list[0];
				await commands.storyUpdateV1({ id: made.id, metaJson: JSON.stringify({ fromDaily: true, ...(profile && { generation: { profileId: profile.id, model: profile.defaultModel } }) }), ...fence() });
				for (const { personId } of await commands.storyListCastV1(made.id)) if (personId !== daily.personaId && !others.includes(personId)) await commands.storyRemoveCastMemberV1(made.id, personId);
				await commands.storySetClockV1({ clockOpId: crypto.randomUUID(), storyId: made.id, clockAtMs: String(Date.now()), driver: "narrative", ...fence() });
				const { updatedAtMs: _, failing: __, ...policy } = await commands.scheduleGetProactivePolicyV1(made.id);
				if (policy.enabled) await commands.scheduleSetProactivePolicyV1({ ...policy, enabled: false });
				await commands.surfaceHandoffToSceneV1({ storyId: made.id, fromChannel: channel, speakerIds: others, audienceIds: [daily.personaId!, ...others], targetPlace: place || null, summaryNote: note, confirm: true, ...fence() });
				await load();
				router.go({ page: "story", id: made.id });
			} catch (error) {
				showError(t("error.create"), error);
			}
		},
		/** Lets people remember a story outside of it. Telling it again replaces what they knew. */
		async tellDaily(story: Story, who: string[], text: string) {
			const daily = story.personaId && (await this.ensureDaily(story.personaId));
			if (!daily) return false;
			try {
				await this.addContacts(daily.id, who);
				const fact = await commands.memoryUpsertWorldFactV1({ storyId: daily.id, kind: "event", factKey: `story:${story.id}`, title: story.title, detail: text, originSeq: "0", storyDate: new Date().toLocaleDateString("sv"), witnessIds: [story.personaId!, ...who] });
				await commands.memoryMutateItemV1({ storyId: daily.id, kind: "world_fact", itemId: fact.id, action: { action: "pin" } });
				changes++;
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		/** Starts a story with one character at once. Their other openings can be swiped to. */
		startWith(person: Person, greeting = 0) {
			const persona = this.persona;
			const all = greetingsOf(person).map(text => fillNames(text, person.name, persona?.name ?? "User"));
			const body = all[greeting];
			return this.create({ title: person.name, personaId: persona?.id ?? null, cast: [person.id], greeting: body ? { characterId: person.id, body, others: all.filter((_, i) => i !== greeting) } : null });
		},
		/** Starts a story. The provider and model of the day stay with it, whatever the app uses later. */
		async create(input: NewStory) {
			const profile = providers.get(settings?.defaultProfileId) ?? providers.list[0];
			const generation = profile && { profileId: profile.id, model: profile.defaultModel };
			const host = input.cast.find(id => hostCastOf(id).length);
			return this.begin({
				from: host ? { kind: "host", id: host } : { kind: "people", ids: input.cast },
				title: input.title,
				personaId: input.personaId,
				openerId: host ? null : (input.greeting?.characterId ?? null),
				openings: input.greeting ? [input.greeting.body, ...input.greeting.others] : [],
				metaJson: JSON.stringify(generation ? { generation } : {}),
				writesFirst: input.writesFirst ?? false,
			});
		},
		/** A story with the setup of another and nothing that happened in it. */
		async startAgain(id: string) {
			const story = this.story(id);
			if (!story) return false;
			const opener = [hostIdOf(story), ...castOf(id)].flatMap(one => people.find(p => p.id === one) ?? []).find(p => greetingsOf(p).length);
			const persona = people.find(p => p.id === story.personaId)?.name ?? "User";
			return this.begin({
				from: { kind: "story", id },
				title: story.title,
				openerId: opener && opener.id !== hostIdOf(story) ? opener.id : null,
				openings: opener ? greetingsOf(opener).map(text => fillNames(text, opener.name, persona)) : [],
				writesFirst: false,
			});
		},
		async begin(input: Parameters<typeof commands.storyStartV1>[0]) {
			try {
				const cast = input.castIds ?? (input.from.kind === "people" ? input.from.ids : input.from.kind === "host" ? hostCastOf(input.from.id).map(p => p.id) : castOf(input.from.id));
				const created = await commands.storyStartV1({ ...input, metaJson: JSON.stringify({ ...parse(input.metaJson ?? "{}"), statusDisplays: cast.length === 1 ? "character" : [] }) });
				await readCasts();
				stories = [...stories, created];
				router.go({ page: "story", id: created.id });
				return true;
			} catch (error) {
				showError(t("error.create"), error);
				return false;
			}
		},
		get changes() {
			return changes;
		},
		get persona() {
			return people.find(p => p.id === settings?.defaultPersonaId) ?? people.find(p => p.kind === "persona");
		},
		async createPerson(kind: "character" | "persona", name: string) {
			try {
				const person = await commands.storyCreatePersonV1({ kind, name });
				peopleRead++;
				people = [...people, person];
				return person;
			} catch (error) {
				showError(t("error.save"), error);
				return null;
			}
		},
		async savePerson(id: string, patch: { name?: string; cardJson?: string; metaJson?: string }, rollbackDraft = false) {
			const before = people.find(p => p.id === id);
			const stamp = writes.stamp;
			try {
				// Autosaving fields retain what was typed; explicit inline drafts can retry after rollback.
				people = people.map(p => (p.id === id ? { ...p, ...patch } : p));
				const saved = await writes.run(id, () => commands.storyUpdatePersonV1({ id, ...patch }));
				if (writes.idle(id)) keepPerson(saved);
				return true;
			} catch (error) {
				const current = people.find(p => p.id === id);
				if (rollbackDraft && before && current && writes.idle(id) && stamp === writes.stamp && Object.entries(patch).every(([key, value]) => current[key as keyof typeof patch] === value)) {
					// Roll back only the fields in this write; unrelated metadata/name/card edits stay.
					keepPerson({ ...current, ...Object.fromEntries(Object.keys(patch).map(key => [key, before[key as keyof typeof patch]])) });
				}
				showError(t("error.save"), error);
				return false;
			}
		},
		/** The pictures someone wears, all at once. Says so to the caller when it fails. */
		async dress(id: string, { avatar, background, expressions }: ReturnType<typeof assetsOf>) {
			const saved = await writes.run(id, () => commands.personSetAssetsV1({ targetId: id, avatarBlobSha256: avatar, backgroundBlobSha256: background, expressions }));
			if (writes.idle(id)) keepPerson(saved);
		},
		async setAvatar(id: string, file: File) {
			try {
				const picture = await shrink(file);
				const { sha256 } = await commands.blobPutV1({ ...fence(), mimeType: picture.type, dataB64: await base64(picture) });
				const { background, expressions } = assetsOf(people.find(p => p.id === id)!);
				const saved = await writes.run(id, () => commands.personSetAssetsV1({ targetId: id, avatarBlobSha256: sha256, backgroundBlobSha256: background, expressions }));
				if (writes.idle(id)) keepPerson(saved);
			} catch (error) {
				showError(t("error.picture"), error);
			}
		},
		async setExpressions(id: string, expressions: { label: string; blobSha256: string }[]) {
			try {
				const { avatar, background } = assetsOf(people.find(p => p.id === id)!);
				const saved = await writes.run(id, () => commands.personSetAssetsV1({ targetId: id, avatarBlobSha256: avatar, backgroundBlobSha256: background, expressions }));
				if (writes.idle(id)) keepPerson(saved);
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async favor(id: string, on: boolean) {
			const person = people.find(p => p.id === id);
			if (person) await this.savePerson(id, { metaJson: JSON.stringify({ ...parse(person.metaJson), favorite: on || undefined }) });
		},
		async saveIntro(id: string, { text, scripts }: { text?: string; scripts?: boolean }) {
			const person = people.find(p => p.id === id);
			if (person) await this.savePerson(id, { metaJson: JSON.stringify({ ...parse(person.metaJson), ...(text === undefined ? {} : { creator_notes: text }), ...(scripts === undefined ? {} : { introScripts: scripts || undefined }) }) });
		},
		/** A card other apps can read. A picture card needs the picture as PNG. A bundle also holds the books and scripts of the person. */
		async exportPerson(id: string, format: "png_v3" | "json_v3" | "png_v2" | "json_v2" | "charx" | "bundle") {
			try {
				const person = people.find(p => p.id === id)!;
				if (format === "charx") {
					const name = `${person.name.replace(/[\\/:*?"<>|]/g, "_")}.charx`;
					const path = await commands.fileOutV1(name);
					await commands.tavernExportArchiveV1({ destPath: path, personId: id });
					return await saveWritten(commands, path, name, "application/zip", Boolean(transport.remote));
				}
				const avatar = assetsOf(person).avatar;
				const lease = !format.startsWith("json") && avatar ? pictures.acquire(avatar) : null;
				let basePngBase64: string | null = null;
				try {
					const url = await lease?.url;
					basePngBase64 = url ? await asPng(url) : null;
				} finally {
					lease?.release();
				}
				const file = await (format === "bundle" ? commands.tavernExportBundleV1({ personId: id, lorebookIds: [], includePng: true, basePngBase64, includeCharacterLibrary: true }) : commands.tavernExportCharacterV1({ personId: id, format, basePngBase64, includeCharacterLibrary: true }));
				await saveFile(file.fileName, new Blob([Uint8Array.from(atob(file.payloadBase64), c => c.charCodeAt(0))], { type: file.mimeType }));
			} catch (error) {
				showError(t("error.export"), error);
			}
		},
		async trashPersonWithSoloStories(id: string, preview: SoloStoryTrashPreviewV1) {
			try {
				await commands.storyTrashPersonWithSoloV1(id, preview);
				await Promise.all([readPeople(), this.visibilityChanged()]);
				return true;
			} catch (error) {
				showError(t("error.delete"), error);
				return false;
			}
		},
		async removePerson(id: string) {
			return this.removePeople([id]);
		},
		async removePeople(ids: string[]) {
			if (!ids.length) return false;
			try {
				await commands.storySoftDeleteV1("person", ids, fence().expectedVisibilityEpoch, fence().expectedRestoreGeneration);
				peopleRead++;
				const gone = new Set(ids);
				people = people.filter(p => !gone.has(p.id) && !gone.has(hostTieOf(p)?.id ?? ""));
				return true;
			} catch (error) {
				showError(t("error.delete"), error);
				return false;
			}
		},
		imports,
		story: (id: string) => stories.find(s => s.id === id),
		/** Takes in what a story became while it was read or written. */
		keepStory(saved: Story) {
			const known = stories.find(s => s.id === saved.id);
			// What was read before a change is older than what is shown.
			if (known && BigInt(saved.updatedAtMs) < BigInt(known.updatedAtMs)) return;
			// Only a change made here, for who may see what now, stays over what the engine says.
			if (known && writes.ahead(saved.id)) saved = { ...saved, metaJson: known.metaJson };
			if (known && (known.updatedAtMs !== saved.updatedAtMs || known.metaJson !== saved.metaJson || known.personaId !== saved.personaId || known.cacheEpoch !== saved.cacheEpoch || known.clock.effectiveClockAtMs !== saved.clock.effectiveClockAtMs)) stories = stories.map(s => (s.id === saved.id ? saved : s));
		},
		/** What a story writes with: its own choice while that provider exists, then the app's. */
		generation(id: string) {
			const saved = generationOf(this.story(id) ?? { metaJson: "{}" });
			const own = providers.get(saved.profileId);
			const profile = own ?? providers.get(settings?.defaultProfileId) ?? providers.list[0];
			return profile && { profile, model: (own && saved.model) || profile.defaultModel };
		},
		/** What gathers and joins memories. */
		get memoryChoice() {
			const chosen = settings?.memoryModel;
			const profile = chosen && providers.get(chosen.profileId);
			return profile && profile.providerKind !== "novelai" ? { profile, model: chosen.model || profile.defaultModel } : null;
		},
		async setGeneration(id: string, profileId: string, model: string, listed?: CatalogModel) {
			try {
				if (listed) await providers.keepPrice(profileId, listed);
				await this.patchStoryMeta(id, { generation: { profileId, model } });
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		/** Who tells the story, and whose experience bounds what they know. A story without characters needs a narrator. */
		telling(id: string): { view: View; focus: Person | undefined } {
			const saved = tellingOf(this.story(id) ?? { metaJson: "{}" });
			const cast = castOf(id);
			const view = cast.length ? (saved.view ?? "characters") : saved.view === null || saved.view === "characters" ? "omniscient" : saved.view;
			const persona = this.story(id)?.personaId ?? null;
			const focusId = saved.focusId !== null && [persona, ...cast].includes(saved.focusId) ? saved.focusId : (persona ?? cast[0] ?? null);
			return { view, focus: people.find(p => p.id === focusId) };
		},
		/** What a reply in the scene is asked with. Null while no provider is there. */
		generationRequest(id: string) {
			const choice = this.generation(id);
			const speakerIds = hereOf(id);
			if (!choice) return null;
			const persona = this.story(id)?.personaId ?? null;
			const { view, focus } = this.telling(id);
			return {
				storyId: id,
				channel: "scene",
				profileId: choice.profile.id,
				modelOverride: choice.model,
				speakerIds,
				audienceIds: [...new Set([persona, ...speakerIds].filter(person => person !== null))],
				groupSecretFilter: speakerIds.length > 1,
				narrator: view === "characters" ? null : { view, focusId: view === "omniscient" ? null : (focus?.id ?? null) },
			};
		},
		/** Values set to `undefined` are taken out. */
		async patchStoryMeta(id: string, patch: Record<string, unknown>) {
			try {
				const metaJson = JSON.stringify({ ...parse(this.story(id)?.metaJson ?? "{}"), ...patch });
				stories = stories.map(s => (s.id === id ? { ...s, metaJson } : s));
				writes.overlay(id);
				const since = writes.stamp;
				const seen = fence();
				// The engine writes there too, so only what changes is sent.
				const metaPatchJson = JSON.stringify(Object.fromEntries(Object.entries(patch).map(([name, value]) => [name, value ?? null])));
				const saved = await writes.run(id, () => commands.storyUpdateV1({ id, metaPatchJson, ...seen }));
				if (since === writes.stamp) this.keepStory(saved);
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async setClock(id: string, change: { clockAtMs: string | null; driver: ClockDriver }) {
			try {
				const clock = await commands.storySetClockV1({ clockOpId: crypto.randomUUID(), storyId: id, ...change, ...fence() });
				stories = stories.map(s => (s.id === id ? { ...s, clock } : s));
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		async setPersona(id: string, personaId: string | null) {
			try {
				const seen = fence();
				// What was shown for the persona before is let go before anything is asked of the engine.
				turnOver();
				const saved = await commands.storyUpdateV1({ id, personaId, clearPersona: personaId === null, ...seen });
				stories = stories.map(s => (s.id === id ? saved : s));
				await readStories();
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		/** `told` lets them know the scenes so far, as if the persona had told them. */
		async addCast(id: string, personId: string, told = false) {
			try {
				await commands.storyAddCastMemberV1(id, personId);
				casts = new Map(casts).set(id, [...(casts.get(id) ?? []), personId]);
				await rereadStory(id);
				if (!told) return;
				const from = this.story(id)?.personaId ?? null;
				await commands.storyAppendEventV1({ storyId: id, channel: "scene", kind: CAUGHT_UP, actorId: personId, audienceIds: [...new Set([from, ...(casts.get(id) ?? [])].filter(p => p !== null))], body: t("cast.caughtUp"), metaJson: JSON.stringify({ from }), ...fence() });
				changes++;
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		unsent,
		/** Puts words that the person did not type into a room's field, remembering what was there so that it can be taken back. */
		write(key: string, text: string, flags: Partial<Omit<Draft, "text" | "pictures">> = { literalDraft: true }) {
			replaced.set(key, unsent.draft(key));
			unsent.write(key, text, flags);
		},
		canTakeBack: (key: string) => replaced.has(key),
		takeBack(key: string) {
			const before = replaced.get(key);
			if (before) unsent.restore(key, before);
			replaced.delete(key);
		},
		/** Requests for a draft of the person's own words that were made since the app opened. */
		drafting: new Set<string>(),
		/** Stories shown for reading only. */
		reading: new SvelteSet<string>(),
		/** Keeps a picture. With a room, only those who were there may see it; with a story, its readers. */
		async savePicture(file: File, where: PictureScope & { audience?: string[]; /** One that moves is kept as it is, for a place where it may. */ moving?: boolean } = {}): Promise<string | null> {
			try {
				const { storyId, channel, audience, moving } = where;
				const whole = moving && (await moves(file));
				if (whole && file.size > MOST_MOVING) {
					showInfo(t("error.movingPicture", { size: String(MOST_MOVING / 1024 / 1024) }));
					return null;
				}
				const picture = whole ? file : await shrink(file, 1536);
				const scope = !storyId ? { kind: "global" as const } : channel && channel !== "scene" ? { kind: "audience" as const, storyId, channel, audienceIds: audience ?? [] } : { kind: "storyPublic" as const, storyId };
				return (await commands.blobPutV1({ ...fence(), mimeType: picture.type, dataB64: await base64(picture), scope })).sha256;
			} catch (error) {
				showError(t("error.picture"), error);
				return null;
			}
		},
		/** The picture on the card of a story. Null goes back to the drawing. */
		async setCover(id: string, sha256: string | null) {
			const story = this.story(id);
			if (!story) return;
			const { avatar, expressions } = assetsOf(story);
			try {
				this.keepStory(await commands.storySetAssetsV1({ targetId: id, avatarBlobSha256: avatar, backgroundBlobSha256: sha256, expressions }));
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		/** Goes on from an event, or from the last one, in another story: a branch inside this one, or a copy beside it. */
		async split(id: string, kind: "branch" | "copy", from: { seq?: string; title?: string } = {}) {
			const story = this.story(id);
			if (!story) return;
			try {
				if (!from.seq && !(await commands.storyTimelinePageV1({ storyId: id, limit: 1 })).events.length) return showInfo(t("stories.nothingYet"));
				const title = from.title?.trim() || t(kind === "copy" ? "stories.copyOf" : "stories.branchOf", { title: story.title });
				// From the end the branch keeps what the story knows there, also what is not shown.
				const made = await commands.storyForkV1({ parentStoryId: id, forkSeq: from.seq ?? null, title });
				const metaJson = JSON.stringify({ ...parse(story.metaJson), statusDisplays: parse(made.metaJson).statusDisplays, pinned: undefined, copy: kind === "copy" || undefined });
				stories = [...stories, await commands.storyUpdateV1({ id: made.id, metaJson, ...fence() })];
				casts = new Map(casts).set(made.id, casts.get(id) ?? []);
				void library.load().catch(() => {});
				router.go({ page: "story", id: made.id });
			} catch (error) {
				showError(t("error.create"), error);
			}
		},
		/** Something was written into a story, and what shows it has to look again. */
		touch: () => void changes++,
		reread: rereadStory,
		/** The story in the list that `id` belongs to. */
		mainStory(id: string) {
			let story = stories.find(s => s.id === id);
			while (story) {
				const parent = parentOf(story);
				if (!parent) break;
				story = parent;
			}
			return story;
		},
		/** Ids of the characters who appear, without the persona. */
		castOf,
		/** Those of them who are in the scene now. */
		hereOf,
		async readAbsent(id: string) {
			if (castOf(id).length > 1) absent = new Map(absent).set(id, await commands.sceneAbsentGetV1(id));
		},
		/** Someone leaves the scene, or comes back. On the phone they know only what they were there for. */
		async setHere(id: string, person: Person, here: boolean) {
			const gone = castOf(id).filter(p => !hereOf(id).includes(p) && p !== person.id);
			const absentIds = here ? gone : [...gone, person.id];
			try {
				const seen = fence();
				await commands.sceneAbsentSetV1(id, absentIds, t(here ? "cast.cameLine" : "cast.leftLine", { name: person.name }), seen.expectedVisibilityEpoch, seen.expectedRestoreGeneration);
				absent = new Map(absent).set(id, absentIds);
				changes++;
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		/** The people of a card, in its order. A card without any is an ordinary character. */
		hostCastOf,
		/** Changes who belongs to a card. They are read again, because stories of the card change with it. */
		async changeHost(work: () => Promise<unknown>) {
			try {
				await work();
				const asked = ++peopleRead;
				const generation = restoreGeneration;
				const [read] = await Promise.all([commands.storyListPeopleV1(false), readCasts(), library.load()]);
				settlePeople(asked, generation, read);
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		/** Whose reading this is: the persona, or the first character of a story without one. */
		readerOf: (id: string) => stories.find(s => s.id === id)?.personaId ?? castOf(id)[0] ?? null,
		async removeCast(id: string, personId: string) {
			try {
				await commands.storyRemoveCastMemberV1(id, personId);
				casts = new Map(casts).set(id, (casts.get(id) ?? []).filter(p => p !== personId));
				await rereadStory(id);
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		/** Puts a character one place earlier or later. */
		moveCast(id: string, personId: string, by: 1 | -1) {
			const order = [...castOf(id)];
			const at = order.indexOf(personId);
			if (at < 0 || !(at + by in order)) return;
			[order[at], order[at + by]] = [order[at + by], order[at]];
			return this.patchStoryMeta(id, { castOrder: order });
		},
		/** Shows an entry of a story, on a phone in place of the drawer. */
		show(story: string, seq: string, words = "", channel: string | null = null, exact?: { uid: string; rev: string }) {
			const known = stories.find(s => s.id === story);
			if (known && isDaily(known)) return this.openPhone(story, channel);
			sought = { story, seq, words, exact };
			if (router.route.page !== "story" || router.route.id !== story) return router.go({ page: "story", id: story });
			if (router.drawer) router.closeDrawer();
		},
		/** Which part of the right column is shown. */
		get panel() {
			return panel;
		},
		set panel(next: string) {
			panel = next;
		},
		/** Stories whose page shows the talk with the agent, each with a question to ask at once. */
		agents,
		/** The read-only Story Assistant; its page replaces the story page while it is open. */
		assistant,
		openAssistant(story: string) {
			if (transport.remote) return;
			void assistant.openForStory(story, liveReadingOf(story));
			router.closeDrawer();
		},
		closeAssistant: () => assistant.clear(),
		openAgent(story: string, question = "") {
			agents.set(story, question);
			router.closeDrawer();
		},
		openPanel(next: string) {
			panel = next;
			if (layout.narrow) router.openDrawer("right");
			else if (!layout.open.right) layout.toggle("right");
		},
		get room() {
			return room;
		},
		setRoom: (story: string, channel: string | null) => void (room = channel ? { story, channel } : null),
		get sought() {
			return sought;
		},
		found: () => void (sought = null),
		person: (id: string | null) => people.find(p => p.id === id),
		/** Shows the choice at once and takes it back if it cannot be saved. */
		async change(patch: Partial<Pick<Settings, "theme" | "themePicture" | "disguiseTheme" | "textLook" | "messageLook" | "colorMode" | "language" | "dateFormat" | "defaultProfileId" | "defaultPersonaId" | "media" | "memoryAutoExtract" | "memoryExtractEvery" | "memoryModel" | "chapterRecent" | "storyCards" | "gameEnabled" | "externalMedia" | "statusPlace" | "noticePlace" | "windowFrame" | "reasoning" | "appFontId" | "textFontId" | "monoFontId" | "deletePermanently" | "music">>) {
			if (!settings) return;
			const before = settings;
			if (patch.dateFormat !== undefined && !validDateFormat(patch.dateFormat)) return;
			show({ ...settings, ...patch });
			if (transport.remote) {
				if (patch.dateFormat !== undefined) localStorage.setItem(remoteDateFormatKey, patch.dateFormat.trim());
				if (patch.music) {
					try {
						const own = await commands.musicSettingsSetV1(patch.music);
						if (settings) show({ ...settings, music: own });
					} catch (error) {
						show(before);
						showError(t("error.save"), error);
						return;
					}
				}
				const remoteEntries = Object.entries(patch).filter(([key]) => !REMOTE_LOCAL_UI_KEYS.has(key));
				if (!remoteEntries.length) {
					void fonts.apply(settings);
					return;
				}
				if (remoteEntries.some(([key]) => !REMOTE_HOST_KEYS.has(key))) {
					show(before);
					showError(t("error.save"), { code: "LINK_FORBIDDEN", message: "Only the host changes this setting", retryable: false });
					return;
				}
				const remotePatch = Object.fromEntries(remoteEntries) as typeof patch;
				try {
					const saved = await writes.run("settings", () => commands.appSettingsSetV1(remotePatch));
					if (writes.idle("settings")) show({ ...saved, ...Object.fromEntries(Object.entries(settings).filter(([key]) => REMOTE_LOCAL_UI_KEYS.has(key))) });
					void fonts.apply(settings);
				} catch (error) {
					show(before);
					showError(t("error.save"), error);
				}
				return;
			}
			try {
				const saved = await writes.run("settings", () =>
					commands.appSettingsSetV1({
						...patch,
						memoryModel: patch.memoryModel === null ? { profileId: "", model: "" } : patch.memoryModel,
						clearDefaultProfile: patch.defaultProfileId === null,
					}),
				);
				if (writes.idle("settings")) show(saved);
				void fonts.apply(saved);
			} catch (error) {
				show(before);
				showError(t("error.save"), error);
			}
		},
		async addTheme(name: string, theme: Theme) {
			const made = await library.add("theme", name, theme);
			if (made && live()) setOwnThemes(library.all("theme"));
			return made;
		},
		async removeTheme(id: string) {
			if (settings?.theme === id) await this.change({ theme: DEFAULT_THEME });
			if (settings?.disguiseTheme === id) await this.change({ disguiseTheme: MESSENGER });
			await library.remove(id);
			if (live()) setOwnThemes(library.all("theme"));
		},
		async savePrompt(key: keyof Settings["utilityPrompts"], text: string) {
			try {
				const saved = await writes.run("settings", () => commands.appSettingsSetV1({ utilityPrompts: { [key]: text } }));
				if (writes.idle("settings")) show(saved);
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async rename(id: string, title: string) {
			try {
				const saved = await commands.storyUpdateV1({ id, title, ...fence() });
				stories = stories.map(s => (s.id === id ? { ...s, title: saved.title, updatedAtMs: saved.updatedAtMs } : s));
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		async remove(id: string) {
			try {
				await commands.storySoftDeleteV1("story", [id], fence().expectedVisibilityEpoch, fence().expectedRestoreGeneration);
				stories = stories.filter(s => s.id !== id);
				if (router.page.page === "story" && router.page.id === id) router.go({ page: "home" });
				await this.visibilityChanged();
				return true;
			} catch (error) {
				showError(t("error.delete"), error);
				return false;
			}
		},
		get connectionState() {
			return connectionState;
		},
		resyncRemote,
		destroy() {
			disposed = true;
			stopStoryEvents?.();
			stopStoryEvents = undefined;
			stopConnectionState?.();
			stopConnectionState = undefined;
			later.destroy();
			this.speech.stop();
			music.destroy();
			tasks.destroy();
			router.destroy();
			layout.destroy();
			frame.destroy();
			fonts.destroy();
			pictures.destroy();
			transport.dispose?.();
		},
		/** Lets characters write first, where that is allowed. */
		get later() {
			return later;
		},
		get outreach() {
			return outreach;
		},
	};
	const outreach = createOutreach(() => app);
	const later = createLater(() => app);
	return app;
}
export type AppState = ReturnType<typeof createApp>;
export const [useApp, provideApp] = createContext<AppState>();
