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
import { applyAppearance, type Appearance } from "./appearance.svelte";
import { createLayout } from "./layout.svelte";
import { createRouter } from "./router.svelte";

export function createApp(transport: TaskTransport) {
	const { commands } = transport;
	const tasks = createTaskStore(transport);
	const router = createRouter();
	const layout = createLayout();
	let settings = $state.raw<Settings | null>(null);
	let stories = $state.raw<Story[]>([]);
	let people = $state.raw<Person[]>([]);
	let loaded = $state(false);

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
			]);
			[stories, people] = lists;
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
		person: (id: string | null) => people.find(p => p.id === id),
		/** Shows the choice at once and takes it back if it cannot be saved. */
		async change(patch: Partial<Appearance>) {
			if (!settings) return;
			const before = settings;
			show({ ...settings, ...patch });
			try {
				show(await commands.appSettingsSetV1(patch));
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
