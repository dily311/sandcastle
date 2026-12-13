import { createStubSceneBackend, type StubBackendOptions } from "./stubBackend";
import type { LiveReply, SceneBackend, SceneEvent, StorySummary, StreamHandle } from "./types";

export { createStubSceneBackend, type StubBackendOptions };

export class SceneStore {
	private backendFactory: () => SceneBackend;
	private backend: SceneBackend;
	private activeStream: StreamHandle | null = null;

	stories = $state<StorySummary[]>([]);
	activeStoryId = $state<string | null>(null);
	events = $state<SceneEvent[]>([]);
	live = $state<LiveReply | null>(null);

	constructor(backend?: SceneBackend | (() => SceneBackend)) {
		this.backendFactory = typeof backend === "function" ? backend : backend ? () => backend : () => createStubSceneBackend();
		this.backend = this.backendFactory();
		this.hydrate();
	}

	get activeStory(): StorySummary | null {
		return this.stories.find((s) => s.id === this.activeStoryId) ?? null;
	}

	get activeLive(): LiveReply | null {
		return this.live && this.live.story === this.activeStoryId ? this.live : null;
	}

	get streaming(): boolean {
		return this.live !== null;
	}

	private hydrate() {
		this.stories = this.backend.listStories();
		const first = this.stories[0]?.id ?? null;
		this.activeStoryId = first;
		this.events = first ? this.backend.loadEvents(first) : [];
		this.live = null;
	}

	selectStory(storyId: string) {
		if (storyId === this.activeStoryId) return;
		if (!this.stories.some((s) => s.id === storyId)) return;
		this.activeStoryId = storyId;
		this.events = this.backend.loadEvents(storyId);
	}

	send(rawText: string) {
		const text = rawText.trim();
		const storyId = this.activeStoryId;
		if (!text || !storyId || this.live) return;

		this.activeStream = this.backend.send(storyId, text, {
			onUserEvent: (event) => {
				if (this.activeStoryId === storyId) {
					this.events = [...this.events, event];
				}
				this.stories = this.backend.listStories();
			},
			onStreamStart: (actor) => {
				this.live = { story: storyId, actor, body: "" };
			},
			onStreamChunk: (body) => {
				if (!this.live || this.live.story !== storyId) return;
				this.live = { ...this.live, body };
			},
			onStreamDone: (event) => {
				this.activeStream = null;
				if (this.live?.story === storyId) {
					this.live = null;
				}
				if (this.activeStoryId === storyId) {
					this.events = [...this.events, event];
				}
				this.stories = this.backend.listStories();
			},
		});
	}

	cancel() {
		this.activeStream?.cancel();
		this.activeStream = null;
		this.live = null;
	}

	reset() {
		this.cancel();
		this.backend = this.backendFactory();
		this.hydrate();
	}
}

export function createSceneStore(backend?: SceneBackend | (() => SceneBackend)): SceneStore {
	return new SceneStore(backend);
}

export const sceneStore = createSceneStore();
