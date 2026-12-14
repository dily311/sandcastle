import { tr } from "$/lib/utils/i18n";
import { createIpcSceneBackend } from "./ipcBackend";
import { storiesChanged } from "./storyEvents";
import type {
	ActorRef,
	AddedSceneImage,
	BranchNode,
	CreateStoryInput,
	DraftReply,
	GenerationOutcome,
	LiveReply,
	PromptPreview,
	SceneBackend,
	SceneBookmark,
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
	private branchLoadSeq = 0;
	private bookmarkLoadSeq = 0;
	private presenceLoadSeq = 0;

	#stories = $state<StorySummary[]>([]);
	get stories(): StorySummary[] {
		return this.#stories;
	}
	set stories(next: StorySummary[]) {
		this.#stories = next;
		storiesChanged();
	}
	activeStoryId = $state<string | null>(null);
	events = $state<SceneEvent[]>([]);
	nextBefore = $state<number | null>(null);
	loadingOlder = $state(false);
	presence = $state<string[]>([]);
	bookmarks = $state<SceneBookmark[]>([]);
	bookmarksLoading = $state(false);
	live = $state<LiveReply | null>(null);
	draftReply = $state<DraftReply | null>(null);
	branchTree = $state<BranchNode | null>(null);
	branchesLoading = $state(false);
	choosing = $state(false);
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

	get hasMore(): boolean {
		return this.nextBefore !== null;
	}

	private async fetchInitialEvents(storyId: string): Promise<{ events: SceneEvent[]; nextBefore: number | null }> {
		if (this.backend.loadPage) {
			return await this.backend.loadPage(storyId, null, 80);
		}
		const events = await this.backend.loadEvents(storyId);
		return { events, nextBefore: null };
	}

	async loadOlderEvents(limit = 50): Promise<number> {
		const storyId = this.activeStoryId;
		const before = this.nextBefore;
		if (!storyId || before === null || this.loadingOlder || !this.backend.loadPage) return 0;
		this.loadingOlder = true;
		try {
			const page = await this.backend.loadPage(storyId, before, limit);
			if (this.activeStoryId !== storyId) return 0;
			const existing = new Set(this.events.map((e) => e.seq));
			const older = page.events.filter((e) => !existing.has(e.seq));
			if (older.length > 0) {
				this.events = [...older, ...this.events];
			}
			this.nextBefore = page.nextBefore;
			return older.length;
		} finally {
			this.loadingOlder = false;
		}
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
		const line = last.kind === "image" ? tr("scene.illust.summary") : last.body;
		this.updateStorySummary(storyId, line, last.at);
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
				const story = list.find((s) => s.id === nextId);
				const [loadedPage, loadedBookmarks, loadedPresence] = await Promise.all([
					this.fetchInitialEvents(nextId),
					this.backend.listBookmarks(nextId).catch(() => []),
					this.backend.getPresence?.(nextId).catch(() => null) ?? Promise.resolve(null),
				]);
				if (this.activeStoryId === nextId) {
					this.events = loadedPage.events;
					this.nextBefore = loadedPage.nextBefore;
					this.bookmarks = loadedBookmarks;
					this.presence = loadedPresence ?? [...(story?.people ?? [])];
					this.updateStorySummaryFromEvents(nextId, loadedPage.events);
				}
			} else {
				this.events = [];
				this.nextBefore = null;
				this.bookmarks = [];
				this.presence = [];
			}
		} finally {
			this.loading = false;
		}
	}

	async selectStory(storyId: string): Promise<void> {
		if (storyId === this.activeStoryId) return;
		if (!this.stories.some((s) => s.id === storyId)) {
			const refreshed = await this.backend.listStories().catch(() => null);
			if (refreshed) this.stories = refreshed;
			if (!this.stories.some((s) => s.id === storyId)) {
				this.stories = [
					...this.stories,
					{
						id: storyId,
						title: "",
						lastLine: "",
						at: null,
						persona: null,
						people: [],
						preset: null,
						profile: null,
					},
				];
			}
		}
		this.activeStoryId = storyId;
		this.events = [];
		this.nextBefore = null;
		this.bookmarks = [];
		this.branchTree = null;
		const story = this.stories.find((s) => s.id === storyId);
		this.presence = [...(story?.people ?? [])];
		const [loadedPage, loadedBookmarks, loadedPresence] = await Promise.all([
			this.fetchInitialEvents(storyId),
			this.backend.listBookmarks(storyId).catch(() => []),
			this.backend.getPresence?.(storyId).catch(() => null) ?? Promise.resolve(null),
		]);
		if (this.activeStoryId === storyId) {
			this.events = loadedPage.events;
			this.nextBefore = loadedPage.nextBefore;
			this.bookmarks = loadedBookmarks;
			if (loadedPresence !== null) this.presence = loadedPresence;
			this.updateStorySummaryFromEvents(storyId, loadedPage.events);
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
		this.nextBefore = null;
		this.bookmarks = [];
		this.presence = [...created.people];
		const [loadedPage, loadedBookmarks, loadedPresence] = await Promise.all([
			this.fetchInitialEvents(created.id).catch(() => ({ events: [], nextBefore: null })),
			this.backend.listBookmarks(created.id).catch(() => []),
			this.backend.getPresence?.(created.id).catch(() => null) ?? Promise.resolve(null),
		]);
		if (this.activeStoryId === created.id) {
			this.events = loadedPage.events;
			this.nextBefore = loadedPage.nextBefore;
			this.bookmarks = loadedBookmarks;
			if (loadedPresence !== null) this.presence = loadedPresence;
			this.updateStorySummaryFromEvents(created.id, loadedPage.events);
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
			candidateCount: 1,
			chosenIndex: 0,
		};

		this.inFlightRequestId = requestId;
		this.cancelling = false;
		this.draftReply = null;
		this.events = [...this.events, optimisticUserEvent];
		this.updateStorySummary(storyId, text, sentAt);
		this.live = { kind: "send", story: storyId, requestId, actor: speakerActor, body: "" };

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

	private async runTargetedGeneration(kind: "regenerate" | "swipe" | "continue", seq: number): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId || this.inFlightRequestId !== null || this.live !== null) return;
		const last = this.events.at(-1);
		if (!last || last.seq !== seq || last.kind !== "assistant") return;

		const requestId = createRequestId();
		const speakerActor = last.actor ?? this.replyActorFor(this.activeStory);

		this.inFlightRequestId = requestId;
		this.cancelling = false;
		this.draftReply = null;
		this.live =
			kind === "continue"
				? {
						kind: "continue",
						story: storyId,
						requestId,
						actor: speakerActor,
						targetSeq: last.seq,
						base: last.body,
						body: "",
					}
				: {
						kind,
						story: storyId,
						requestId,
						actor: speakerActor,
						targetSeq: last.seq,
						body: "",
					};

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
				this.events = reloaded;
			}

			const summarySource = reloaded ?? (this.activeStoryId === storyId ? this.events : []);
			this.updateStorySummaryFromEvents(storyId, summarySource);
		};

		this.finalizeInFlight = handleDone;

		const callbacks = {
			onDelta: (delta: string) => {
				if (this.inFlightRequestId !== requestId || !this.live) return;
				this.live = { ...this.live, body: this.live.body + delta };
			},
			onDone: (outcome: GenerationOutcome) => {
				void handleDone(outcome);
			},
		};

		try {
			if (kind === "continue") {
				await this.backend.continueLast(storyId, last.seq, requestId, callbacks);
			} else if (kind === "swipe") {
				await this.backend.swipeGenerate(storyId, last.seq, requestId, callbacks);
			} else {
				await this.backend.regenerate(storyId, last.seq, requestId, callbacks);
			}
		} catch (err) {
			const message = err instanceof Error ? err.message : undefined;
			await handleDone("failed", message);
		}
	}

	async regenerate(seq: number): Promise<void> {
		await this.runTargetedGeneration("regenerate", seq);
	}

	async swipeGenerate(seq: number): Promise<void> {
		await this.runTargetedGeneration("swipe", seq);
	}

	async continueLast(seq: number): Promise<void> {
		await this.runTargetedGeneration("continue", seq);
	}

	async chooseCandidate(seq: number, index: number): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId || this.streaming || this.choosing) return;
		const target = this.events.find((e) => e.seq === seq);
		if (!target || target.kind !== "assistant") return;
		const total = Math.max(target.candidateCount, 1);
		if (index < 0 || index >= total || index === target.chosenIndex) return;

		this.choosing = true;
		try {
			await this.backend.chooseCandidate(storyId, seq, index);
			const reloaded = await this.backend.loadEvents(storyId);
			if (this.activeStoryId === storyId) {
				this.events = reloaded;
				this.updateStorySummaryFromEvents(storyId, reloaded);
			}
		} finally {
			this.choosing = false;
		}
	}

	async editMessage(seq: number, content: string): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId || this.streaming) return;
		const target = this.events.find((e) => e.seq === seq);
		if (!target || content === target.body) return;
		await this.backend.editMessage(storyId, seq, content);
		const reloaded = await this.backend.loadEvents(storyId);
		if (this.activeStoryId === storyId) {
			this.events = reloaded;
			this.updateStorySummaryFromEvents(storyId, reloaded);
		}
	}

	async deleteMessage(seq: number): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId || this.streaming) return;
		await this.backend.deleteMessage(storyId, seq);
		const [reloaded, loadedBookmarks] = await Promise.all([
			this.backend.loadEvents(storyId),
			this.backend.listBookmarks(storyId).catch(() => this.bookmarks),
		]);
		if (this.activeStoryId === storyId) {
			this.events = reloaded;
			this.bookmarks = loadedBookmarks;
			this.updateStorySummaryFromEvents(storyId, reloaded);
		}
	}

	async setMessageHidden(seq: number, hidden: boolean): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId || this.streaming) return;
		await this.backend.setMessageHidden(storyId, seq, hidden);
		const reloaded = await this.backend.loadEvents(storyId);
		if (this.activeStoryId === storyId) {
			this.events = reloaded;
		}
	}

	async renameStory(storyId: string, rawTitle: string): Promise<void> {
		const title = rawTitle.trim();
		if (!title) return;
		await this.backend.renameStory(storyId, title);
		const refreshed = await this.backend.listStories().catch(() => null);
		if (refreshed) {
			this.stories = refreshed;
		} else {
			this.stories = this.stories.map((s) => (s.id === storyId ? { ...s, title } : s));
		}
	}

	async pinStory(storyId: string, pinned: boolean): Promise<void> {
		await this.backend.pinStory(storyId, pinned);
		const refreshed = await this.backend.listStories().catch(() => null);
		if (refreshed) {
			this.stories = refreshed;
		} else {
			this.stories = this.stories.map((s) => (s.id === storyId ? { ...s, pinned } : s));
		}
	}

	async deleteStory(storyId: string): Promise<void> {
		await this.backend.deleteStory(storyId);
		const refreshed = await this.backend.listStories().catch(() => null);
		const nextStories = refreshed ? refreshed : this.stories.filter((s) => s.id !== storyId);
		this.stories = nextStories;
		if (this.activeStoryId !== storyId) return;
		const nextId = nextStories[0]?.id ?? null;
		this.activeStoryId = nextId;
		this.draftReply = null;
		this.branchTree = null;
		if (nextId) {
			const story = nextStories.find((s) => s.id === nextId);
			const [loaded, loadedBookmarks, loadedPresence] = await Promise.all([
				this.backend.loadEvents(nextId).catch(() => []),
				this.backend.listBookmarks(nextId).catch(() => []),
				this.backend.getPresence?.(nextId).catch(() => null) ?? Promise.resolve(null),
			]);
			if (this.activeStoryId === nextId) {
				this.events = loaded;
				this.bookmarks = loadedBookmarks;
				this.presence = loadedPresence ?? [...(story?.people ?? [])];
				this.updateStorySummaryFromEvents(nextId, loaded);
			}
		} else {
			this.events = [];
			this.bookmarks = [];
			this.presence = [];
		}
	}

	async forkAt(seq: number): Promise<string | null> {
		const storyId = this.activeStoryId;
		if (!storyId) return null;
		const parentStory = this.activeStory;
		const newStoryId = await this.backend.forkAt(storyId, seq);

		const refreshed = await this.backend.listStories().catch(() => null);
		if (refreshed) {
			this.stories = refreshed;
		}
		if (!this.stories.some((s) => s.id === newStoryId)) {
			this.stories = [
				{
					id: newStoryId,
					title: parentStory?.title ?? "",
					lastLine: "",
					at: null,
					persona: parentStory?.persona ?? null,
					people: parentStory ? [...parentStory.people] : [],
					preset: parentStory?.preset ?? null,
					profile: parentStory?.profile ?? null,
					personaActor: parentStory?.personaActor ?? null,
					castActors: parentStory?.castActors ? [...parentStory.castActors] : [],
				},
				...this.stories,
			];
		}

		this.activeStoryId = newStoryId;
		this.draftReply = null;
		this.events = [];
		this.bookmarks = [];
		this.branchTree = null;
		this.presence = [...(parentStory?.people ?? [])];
		const [loaded, loadedBookmarks, loadedPresence] = await Promise.all([
			this.backend.loadEvents(newStoryId),
			this.backend.listBookmarks(newStoryId).catch(() => []),
			this.backend.getPresence?.(newStoryId).catch(() => null) ?? Promise.resolve(null),
		]);
		if (this.activeStoryId === newStoryId) {
			this.events = loaded;
			this.bookmarks = loadedBookmarks;
			if (loadedPresence !== null) this.presence = loadedPresence;
			this.updateStorySummaryFromEvents(newStoryId, loaded);
		}
		return newStoryId;
	}

	async loadBranches(storyId = this.activeStoryId): Promise<BranchNode | null> {
		if (!storyId) {
			this.branchTree = null;
			return null;
		}
		const seq = ++this.branchLoadSeq;
		this.branchesLoading = true;
		try {
			const tree = await this.backend.listBranches(storyId);
			if (seq === this.branchLoadSeq && this.activeStoryId === storyId) {
				this.branchTree = tree;
			}
			return tree;
		} catch {
			if (seq === this.branchLoadSeq && this.activeStoryId === storyId) {
				this.branchTree = null;
			}
			return null;
		} finally {
			if (seq === this.branchLoadSeq) {
				this.branchesLoading = false;
			}
		}
	}

	async addImage(fileName: string, bytes: number[]): Promise<AddedSceneImage | null> {
		const storyId = this.activeStoryId;
		if (!storyId || this.streaming) return null;
		const afterSeq = this.events.at(-1)?.seq ?? null;
		const added = await this.backend.addImage(storyId, afterSeq, fileName, bytes);
		const reloaded = await this.backend.loadEvents(storyId);
		if (this.activeStoryId === storyId) {
			this.events = reloaded;
			this.updateStorySummaryFromEvents(storyId, reloaded);
		}
		return added;
	}

	async loadBookmarks(storyId = this.activeStoryId): Promise<SceneBookmark[]> {
		if (!storyId) {
			this.bookmarks = [];
			return [];
		}
		const seq = ++this.bookmarkLoadSeq;
		this.bookmarksLoading = true;
		try {
			const list = await this.backend.listBookmarks(storyId);
			if (seq === this.bookmarkLoadSeq && this.activeStoryId === storyId) {
				this.bookmarks = list;
			}
			return list;
		} catch {
			if (seq === this.bookmarkLoadSeq && this.activeStoryId === storyId) {
				this.bookmarks = [];
			}
			return [];
		} finally {
			if (seq === this.bookmarkLoadSeq) {
				this.bookmarksLoading = false;
			}
		}
	}

	async addBookmark(seq: number, note: string | null = null): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId) return;
		await this.backend.addBookmark(storyId, seq, note);
		await this.loadBookmarks(storyId);
	}

	async removeBookmark(seq: number): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId) return;
		await this.backend.removeBookmark(storyId, seq);
		await this.loadBookmarks(storyId);
	}

	async toggleBookmark(seq: number): Promise<"added" | "removed" | null> {
		const storyId = this.activeStoryId;
		if (!storyId) return null;
		const exists = this.bookmarks.some((b) => b.seq === seq);
		if (exists) {
			await this.removeBookmark(seq);
			return "removed";
		}
		await this.addBookmark(seq, null);
		return "added";
	}

	async loadPresence(storyId = this.activeStoryId): Promise<string[]> {
		if (!storyId) {
			this.presence = [];
			return [];
		}
		const seq = ++this.presenceLoadSeq;
		const fallback = this.stories.find((s) => s.id === storyId)?.people ?? [];
		try {
			const ids = await this.backend.getPresence?.(storyId);
			const resolved = Array.isArray(ids) ? ids : [...fallback];
			if (seq === this.presenceLoadSeq && this.activeStoryId === storyId) {
				this.presence = resolved;
			}
			return resolved;
		} catch {
			if (seq === this.presenceLoadSeq && this.activeStoryId === storyId) {
				this.presence = [...fallback];
			}
			return [...fallback];
		}
	}

	async setPresence(people: string[]): Promise<void> {
		const storyId = this.activeStoryId;
		if (!storyId) return;
		const prev = this.presence;
		this.presence = [...people];
		try {
			await this.backend.setPresence?.(storyId, people);
		} catch (err) {
			if (this.activeStoryId === storyId) this.presence = prev;
			throw err;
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
		this.choosing = false;
		this.live = null;
		this.backend.dispose?.();
	}

	reset() {
		this.dispose();
		this.backend = this.backendFactory();
		this.stories = [];
		this.activeStoryId = null;
		this.events = [];
		this.presence = [];
		this.presenceLoadSeq = 0;
		this.bookmarks = [];
		this.bookmarksLoading = false;
		this.bookmarkLoadSeq = 0;
		this.draftReply = null;
		this.branchTree = null;
		this.branchesLoading = false;
		this.branchLoadSeq = 0;
	}
}

export function createSceneStore(backend?: SceneBackend | (() => SceneBackend)): SceneStore {
	return new SceneStore(backend);
}

export const sceneStore = createSceneStore();
