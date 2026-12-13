import { tr } from "$/lib/utils/i18n";
import { createIpcSceneBackend } from "./ipcBackend";
import type {
	ActorRef,
	CreateStoryInput,
	DraftReply,
	GenerationOutcome,
	LiveReply,
	PromptPreview,
	SceneBackend,
	SceneEvent,
	StoryOptions,
	StorySummary,
} from "./types";

export { createIpcSceneBackend };

function summarizeLine(body: string): string {
	return body.replace(/\s+/g, " ").trim().slice(0, 80);
}

function createRequestId(): string {
	if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
		return crypto.randomUUID();
	}
	return `req-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

export class SceneStore {
	private backendFactory: () => SceneBackend;
	private backend: SceneBackend;
	private inFlightRequestId: string | null = null;
	private finalizeInFlight: ((outcome: GenerationOutcome, error?: string) => Promise<void>) | null = null;

	stories = $state<StorySummary[]>([]);
	activeStoryId = $state<string | null>(null);
	events = $state<SceneEvent[]>([]);
	live = $state<LiveReply | null>(null);
	draftReply = $state<DraftReply | null>(null);
	loading = $state(false);
	cancelling = $state(false);

	constructor(backend?: SceneBackend | (() => SceneBackend)) {
		this.backendFactory =
			typeof backend === "function" ? backend : backend ? () => backend : () => createIpcSceneBackend();
		this.backend = this.backendFactory();
	}

	get activeStory(): StorySummary | null {
		return this.stories.find((s) => s.id === this.activeStoryId) ?? null;
	}

	get activeLive(): LiveReply | null {
		return this.live && this.live.story === this.activeStoryId ? this.live : null;
	}

	get activeDraft(): DraftReply | null {
		return this.draftReply && this.draftReply.story === this.activeStoryId ? this.draftReply : null;
	}

	get streaming(): boolean {
		return this.live !== null || this.inFlightRequestId !== null;
	}

	private updateStorySummary(storyId: string, body: string, at: number) {
		this.stories = this.stories.map((s) =>
			s.id === storyId ? { ...s, lastLine: summarizeLine(body), at } : s,
		);
	}

	private updateStorySummaryFromEvents(storyId: string, list: SceneEvent[]) {
		const last = list.at(-1);
		if (!last) return;
		this.updateStorySummary(storyId, last.body, last.at);
	}

	private userActorFor(story: StorySummary | null): ActorRef {
		if (story?.personaActor) return { ...story.personaActor };
		return { id: story?.persona ?? "user", name: tr("scene.meFallback") };
	}

	private replyActorFor(story: StorySummary | null): ActorRef {
		if (story?.castActors?.[0]) return { ...story.castActors[0] };
		if (story?.people?.[0]) return { id: story.people[0], name: story.people[0] };
		return { id: "ai", name: "AI" };
	}

	async load(): Promise<void> {
		this.loading = true;
		try {
			const list = await this.backend.listStories();
			this.stories = list;
			const nextId =
				this.activeStoryId && list.some((s) => s.id === this.activeStoryId)
					? this.activeStoryId
					: (list[0]?.id ?? null);
			this.activeStoryId = nextId;
			if (nextId) {
				const loaded = await this.backend.loadEvents(nextId);
				if (this.activeStoryId === nextId) {
					this.events = loaded;
					this.updateStorySummaryFromEvents(nextId, loaded);
				}
			} else {
				this.events = [];
			}
		} finally {
			this.loading = false;
		}
	}

	async selectStory(storyId: string): Promise<void> {
		if (storyId === this.activeStoryId) return;
		if (!this.stories.some((s) => s.id === storyId)) return;
		this.activeStoryId = storyId;
		this.events = [];
		const loaded = await this.backend.loadEvents(storyId);
		if (this.activeStoryId === storyId) {
			this.events = loaded;
			this.updateStorySummaryFromEvents(storyId, loaded);
		}
	}

	async loadStoryOptions(): Promise<StoryOptions> {
		return await this.backend.loadStoryOptions();
	}

	async createStory(input: CreateStoryInput): Promise<StorySummary> {
		const created = await this.backend.createStory(input);
		const refreshed = await this.backend.listStories().catch(() => null);
		if (refreshed && refreshed.some((s) => s.id === created.id)) {
			this.stories = refreshed;
		} else {
			this.stories = [created, ...(refreshed ?? this.stories).filter((s) => s.id !== created.id)];
		}
		this.activeStoryId = created.id;
		this.draftReply = null;
		const loaded = await this.backend.loadEvents(created.id).catch(() => []);
		if (this.activeStoryId === created.id) {
			this.events = loaded;
			this.updateStorySummaryFromEvents(created.id, loaded);
		}
		return created;
	}

	async previewPrompt(storyId = this.activeStoryId): Promise<PromptPreview> {
		if (!storyId) return { messages: [] };
		return await this.backend.previewPrompt(storyId);
	}

	async send(rawText: string): Promise<void> {
		const text = rawText.trim();
		const storyId = this.activeStoryId;
		if (!text || !storyId || this.inFlightRequestId !== null || this.live !== null) return;

		const story = this.activeStory;
		const requestId = createRequestId();
		const prevLastSeq = this.events.at(-1)?.seq ?? 0;
		const sentAt = Date.now();
		const userActor = this.userActorFor(story);
		const speakerActor = this.replyActorFor(story);

		const optimisticUserEvent: SceneEvent = {
			story: storyId,
			seq: prevLastSeq + 1,
			at: sentAt,
			actor: userActor,
			kind: "user",
			body: text,
		};

		this.inFlightRequestId = requestId;
		this.cancelling = false;
		this.draftReply = null;
		this.events = [...this.events, optimisticUserEvent];
		this.updateStorySummary(storyId, text, sentAt);
		this.live = { story: storyId, requestId, actor: speakerActor, body: "" };

		const handleDone = async (outcome: GenerationOutcome, error?: string) => {
			if (this.inFlightRequestId !== requestId) return;
			const partialBody = this.live?.body ?? "";
			const replyActor = this.live?.actor ?? speakerActor;
			this.inFlightRequestId = null;
			this.finalizeInFlight = null;
			this.cancelling = false;
			this.live = null;
			this.draftReply =
				outcome !== "completed"
					? {
							story: storyId,
							actor: replyActor,
							body: partialBody,
							status: outcome,
							error,
						}
					: null;

			let reloaded: SceneEvent[] | null = null;
			try {
				reloaded = await this.backend.loadEvents(storyId);
			} catch {
				reloaded = null;
			}

			if (this.activeStoryId === storyId && reloaded !== null) {
				if (outcome === "completed") {
					this.events = reloaded;
				} else {
					const hasUserLine = reloaded.some(
						(e) => e.kind === "user" && e.body === text && e.seq > prevLastSeq,
					);
					this.events = hasUserLine ? reloaded : [...reloaded, optimisticUserEvent];
				}
			}

			const summarySource = reloaded ?? (this.activeStoryId === storyId ? this.events : []);
			this.updateStorySummaryFromEvents(storyId, summarySource);
		};

		this.finalizeInFlight = handleDone;

		try {
			await this.backend.send(storyId, text, requestId, {
				onDelta: (delta) => {
					if (this.inFlightRequestId !== requestId || !this.live) return;
					this.live = { ...this.live, body: this.live.body + delta };
				},
				onDone: (outcome) => {
					void handleDone(outcome);
				},
			});
		} catch (err) {
			const message = err instanceof Error ? err.message : undefined;
			await handleDone("failed", message);
		}
	}

	async cancel(): Promise<void> {
		const requestId = this.inFlightRequestId;
		if (!requestId || this.cancelling) return;
		this.cancelling = true;
		try {
			const ok = await this.backend.cancel(requestId);
			if (!ok && this.inFlightRequestId === requestId && this.finalizeInFlight) {
				await this.finalizeInFlight("cancelled");
			}
		} catch {
			if (this.inFlightRequestId === requestId) {
				this.cancelling = false;
			}
		}
	}

	dismissDraft() {
		this.draftReply = null;
	}

	dispose() {
		this.inFlightRequestId = null;
		this.finalizeInFlight = null;
		this.cancelling = false;
		this.live = null;
		this.backend.dispose?.();
	}

	reset() {
		this.dispose();
		this.backend = this.backendFactory();
		this.stories = [];
		this.activeStoryId = null;
		this.events = [];
		this.draftReply = null;
	}
}

export function createSceneStore(backend?: SceneBackend | (() => SceneBackend)): SceneStore {
	return new SceneStore(backend);
}

export const sceneStore = createSceneStore();
