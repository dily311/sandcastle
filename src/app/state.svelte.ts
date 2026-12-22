import { createContext } from "svelte";
import type {
	AppSettingsV1_Serialize as Settings,
	PersonRecordV1_Serialize as Person,
	StoryRecordV1_Serialize as Story,
} from "$/lib/bindings";
import type { TaskTransport } from "$/lib/ipc/transport";
import { createTaskStore } from "$/lib/taskStore.svelte";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { applyAppearance } from "./appearance.svelte";
import { createLayout } from "./layout.svelte";
import { createProviders } from "./providers.svelte";
import { createRouter } from "./router.svelte";

const LAST_STORY = "sandcastle.lastStory";

export function createApp(transport: TaskTransport) {
	const { commands } = transport;
	const tasks = createTaskStore(transport);
	const router = createRouter();
	const layout = createLayout();
	const providers = createProviders(commands);
	let settings = $state.raw<Settings | null>(null);
	let stories = $state.raw<Story[]>([]);
	let people = $state.raw<Person[]>([]);
	let casts = $state.raw(new Map<string, string[]>());
	let loaded = $state(false);
	let creating = $state(false);
	let previews = $state.raw(new Map<string, { at: string; text: string }>());
	let lastStory = $state(localStorage.getItem(LAST_STORY));

	const recent = $derived(stories.filter(s => !parentOf(s)).sort((a, b) => Number(BigInt(b.updatedAtMs) - BigInt(a.updatedAtMs))));

	/** A branch whose original was deleted stands on its own. */
	function parentOf(story: Story) {
		return stories.find(s => s.id === story.parentId);
	}
	function show(next: Settings) {
		settings = next;
		applyAppearance(next);
	}
	async function load() {
		try {
			const [saved, ...lists] = await Promise.all([
				commands.appSettingsGetV1(),
				commands.storyListV1(false),
				commands.storyListPeopleV1(false),
				commands.storyCastsV1(),
				providers.load(),
			]);
			[stories, people] = lists;
			casts = new Map(lists[2].map(c => [c.storyId, c.personIds]));
			show(saved);
			loaded = true;
		} catch (error) {
			showError(t("error.load"), error);
		}
	}

	return {
		transport,
		commands,
		tasks,
		router,
		layout,
		providers,
		get settings() {
			return settings;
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
		get lastStory() {
			return lastStory;
		},
		/** Remembers which story was read last on this device. */
		visit(id: string) {
			const main = this.mainStory(id);
			if (!main || main.id === lastStory) return;
			lastStory = main.id;
			localStorage.setItem(LAST_STORY, main.id);
		},
		hasBranches: (id: string) => stories.some(s => s.parentId === id),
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
		get creating() {
			return creating;
		},
		newStory: () => void (creating = true),
		endNewStory: () => void (creating = false),
		async create(title: string, personaId: string | null) {
			try {
				const story = await commands.storyCreateV1({ title, personaId, clockDriver: "narrative", initialClockAtMs: String(Date.now()) });
				stories = [...stories, story];
				router.go({ page: "story", id: story.id });
				return true;
			} catch (error) {
				showError(t("error.create"), error);
				return false;
			}
		},
		story: (id: string) => stories.find(s => s.id === id),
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
		castOf: (id: string) => casts.get(id) ?? [],
		person: (id: string | null) => people.find(p => p.id === id),
		/** Shows the choice at once and takes it back if it cannot be saved. */
		async change(patch: Partial<Pick<Settings, "theme" | "colorMode" | "language" | "defaultProfileId">>) {
			if (!settings) return;
			const before = settings;
			show({ ...settings, ...patch });
			try {
				show(await commands.appSettingsSetV1({ ...patch, clearDefaultProfile: patch.defaultProfileId === null }));
			} catch (error) {
				show(before);
				showError(t("error.save"), error);
			}
		},
		async rename(id: string, title: string) {
			try {
				const saved = await commands.storyUpdateV1({ id, title });
				stories = stories.map(s => (s.id === id ? { ...s, title: saved.title, updatedAtMs: saved.updatedAtMs } : s));
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		async remove(id: string) {
			try {
				await commands.storySoftDeleteV1("story", [id]);
				stories = stories.filter(s => s.id !== id);
				if (router.route.page === "story" && router.route.id === id) router.go({ page: "home" });
				return true;
			} catch (error) {
				showError(t("error.delete"), error);
				return false;
			}
		},
		destroy() {
			tasks.destroy();
			router.destroy();
			layout.destroy();
		},
	};
}
export type AppState = ReturnType<typeof createApp>;
export const [useApp, provideApp] = createContext<AppState>();
