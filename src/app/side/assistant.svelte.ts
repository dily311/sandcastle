import type {
	commands as Commands,
	StoryAssistantAnswerV1_Serialize as Answer,
	StoryAssistantEvidenceV1 as Evidence,
	StoryAssistantPreviewV1 as Preview,
	StoryAssistantSearchResultV1 as SearchResult,
	StoryAssistantSessionV1 as Session,
} from "$/lib/bindings";
import type { createTaskStore } from "$/lib/taskStore.svelte";

type TaskStore = ReturnType<typeof createTaskStore>;

export interface AssistantFence {
	expectedVisibilityEpoch: string | null;
	expectedRestoreGeneration: string | null;
}

export interface AssistantDeps {
	fence: () => AssistantFence;
	isRemote: () => boolean;
}

export function createAssistant(commands: typeof Commands, tasks: TaskStore, deps: AssistantDeps) {
	let open = $state(false);
	let session = $state<Session | null>(null);
	let storyId = $state<string | null>(null);
	let question = $state("");
	let includeMemories = $state(true);
	let cutoffSeq = $state<string | null>(null);
	let cutoffSummary = $state<string | null>(null);
	let searchResult = $state.raw<SearchResult | null>(null);
	let preview = $state.raw<Preview | null>(null);
	let selectedIds = $state.raw<string[]>([]);
	let loading = $state(false);
	let previewLoading = $state(false);
	let sending = $state(false);
	let activeTaskId = $state<string | null>(null);
	let activeTaskVersion = $state<string | null>(null);
	let activeRequestId = $state<string | null>(null);
	let answer = $state.raw<Answer | null>(null);
	let errorMessage = $state<unknown>(null);
	let jumpingToSource = $state(false);
	/** Incremented on every clear/context-change to unconditionally drop late async responses. */
	let sessionGen = 0;

	async function ensureSession(targetStoryId: string, gen: number): Promise<Session | null> {
		if (deps.isRemote()) return null;
		if (session && session.storyId === targetStoryId) return session;
		const prev = session?.sessionId;
		if (prev) {
			session = null;
			void commands.storyAssistantClearV1(prev).catch(() => {});
		}
		const opened = await commands.storyAssistantOpenV1(targetStoryId);
		if (gen !== sessionGen) {
			void commands.storyAssistantClearV1(opened.sessionId).catch(() => {});
			return null;
		}
		session = opened;
		storyId = targetStoryId;
		return opened;
	}

	async function openForStory(targetStoryId: string, initialCutoff?: { seq: string; summary?: string | null } | null) {
		if (deps.isRemote()) return;
		if (storyId && storyId !== targetStoryId) {
			clear();
		}
		open = true;
		storyId = targetStoryId;
		jumpingToSource = false;
		if (initialCutoff?.seq && !cutoffSeq) {
			cutoffSeq = initialCutoff.seq;
			cutoffSummary = initialCutoff.summary ?? null;
		}
		const gen = sessionGen;
		errorMessage = null;
		try {
			await ensureSession(targetStoryId, gen);
		} catch (e) {
			if (gen === sessionGen) errorMessage = e;
		}
	}

	function setCutoff(seq: string | null, summary: string | null = null) {
		cutoffSeq = seq;
		cutoffSummary = summary;
	}

	function setIncludeMemories(next: boolean) {
		if (includeMemories === next || sending) return;
		includeMemories = next;
		resetResults();
	}

	function resetResults() {
		searchResult = null;
		preview = null;
		previewLoading = false;
		selectedIds = [];
		answer = null;
		errorMessage = null;
	}

	async function runSearch(nextQuestion?: string, explicitCutoff?: string) {
		if (deps.isRemote() || !storyId || loading || sending) return;
		const q = (nextQuestion ?? question).trim();
		const cutoff = (explicitCutoff ?? cutoffSeq)?.trim() ?? "";
		if (!q || !cutoff) return;
		question = q;
		cutoffSeq = cutoff;
		const gen = sessionGen;
		loading = true;
		resetResults();
		activeTaskId = null;
		activeTaskVersion = null;
		activeRequestId = null;
		try {
			const s = await ensureSession(storyId, gen);
			if (!s || gen !== sessionGen) return;
			const f = deps.fence();
			const res = await commands.storyAssistantSearchV1({
				sessionId: s.sessionId,
				storyId: s.storyId,
				question: q,
				cutoffSeq: cutoff,
				includeMemories,
				profileId: null,
				modelOverride: null,
				expectedVisibilityEpoch: f.expectedVisibilityEpoch,
				expectedRestoreGeneration: f.expectedRestoreGeneration,
			});
			if (gen !== sessionGen) return;
			searchResult = res;
			preview = res.defaultPreview;
			selectedIds = res.defaultPreview
				? [...res.defaultPreview.selectedEvidenceIds]
				: res.items.filter(it => it.selectedByDefault).map(it => it.id);
		} catch (e) {
			if (gen === sessionGen) errorMessage = e;
		} finally {
			if (gen === sessionGen) loading = false;
		}
	}

	async function refreshPreview(nextIds: string[], profileId: string | null = null, modelOverride: string | null = null) {
		if (deps.isRemote() || !session || !searchResult || previewLoading || sending) return;
		const search = searchResult;
		preview = null;
		const gen = sessionGen;
		selectedIds = [...nextIds];
		previewLoading = true;
		errorMessage = null;
		try {
			const nextPreview = await commands.storyAssistantPreviewV1({
				sessionId: session.sessionId,
				searchId: searchResult.searchId,
				storyId: searchResult.storyId,
				selectedEvidenceIds: nextIds,
				profileId,
				modelOverride,
				expectedVisibilityEpoch: searchResult.visibilityEpoch,
				expectedRestoreGeneration: searchResult.restoreGeneration,
			});
			if (gen !== sessionGen || search !== searchResult) return;
			preview = nextPreview;
		} catch (e) {
			if (gen === sessionGen && search === searchResult) errorMessage = e;
		} finally {
			if (gen === sessionGen && search === searchResult) previewLoading = false;
		}
	}

	async function toggleEvidence(evidenceId: string) {
		const next = selectedIds.includes(evidenceId)
			? selectedIds.filter(id => id !== evidenceId)
			: [...selectedIds, evidenceId];
		await refreshPreview(next);
	}

	async function startAnswer() {
		if (deps.isRemote() || !session || !searchResult || !preview || !preview.canSend || !includeMemories || previewLoading || sending) return;
		if (
			!preview.resolvedProfileId ||
			!preview.resolvedProviderKind ||
			preview.resolvedProviderTarget == null ||
			!preview.resolvedCredentialDigest ||
			!preview.resolvedModel ||
			!preview.estimatedMicrousd
		) {
			return;
		}
		const gen = sessionGen;
		const reqId = crypto.randomUUID();
		sending = true;
		errorMessage = null;
		answer = null;
		activeRequestId = reqId;
		try {
			const submitted = await commands.storyAssistantStartV1({
				requestId: reqId,
				sessionId: session.sessionId,
				searchId: searchResult.searchId,
				previewId: preview.previewId,
				storyId: searchResult.storyId,
				cutoffSeq: searchResult.cutoffSeq,
				selectedEvidenceIds: [...preview.selectedEvidenceIds],
				expectedProfileId: preview.resolvedProfileId,
				expectedProviderKind: preview.resolvedProviderKind,
				expectedProviderTarget: preview.resolvedProviderTarget,
				expectedCredentialDigest: preview.resolvedCredentialDigest,
				expectedModel: preview.resolvedModel,
				expectedCanonicalPromptDigest: preview.canonicalPromptDigest,
				expectedPricingDigest: preview.pricingDigest,
				expectedEstimatedMicrousd: preview.estimatedMicrousd,
				expectedMaxOutputTokens: preview.effectiveMaxOutputTokens,
				expectedVisibilityEpoch: searchResult.visibilityEpoch,
				expectedRestoreGeneration: searchResult.restoreGeneration,
			});
			if (gen !== sessionGen) return;
			activeTaskId = submitted.task.id;
			activeTaskVersion = submitted.task.version;
			await tasks.resync();
		} catch (e) {
			if (gen === sessionGen) {
				errorMessage = e;
				sending = false;
			}
		}
	}

	async function checkTaskCompletion() {
		const gen = sessionGen;
		if (!session || !activeTaskId || !activeRequestId) return;
		const task = tasks.snapshot?.tasks.find(t => t.id === activeTaskId);
		if (!task) return;
		activeTaskVersion = task.version;
		if (task.status === "completed") {
			try {
				const fetched = await commands.storyAssistantResultV1(session.sessionId, activeRequestId);
				if (gen !== sessionGen) return;
				if (fetched) {
					answer = fetched;
					sending = false;
				}
			} catch (e) {
				if (gen === sessionGen) {
					errorMessage = e;
					sending = false;
				}
			}
		} else if (task.status === "failed" || task.status === "cancelled" || task.status === "interrupted") {
			if (gen !== sessionGen) return;
			if (task.status === "failed" && task.error) {
				errorMessage = task.error;
			}
			sending = false;
		}
	}

	async function cancelAnswer() {
		if (!session || !activeTaskId || !activeTaskVersion) return;
		const gen = sessionGen;
		try {
			await commands.storyAssistantCancelV1(session.sessionId, activeTaskId, activeTaskVersion);
			if (gen !== sessionGen) return;
			await tasks.resync();
			sending = false;
		} catch (e) {
			if (gen === sessionGen) errorMessage = e;
		}
	}

	function beginSourceJump() {
		if (open && storyId) {
			jumpingToSource = true;
		}
	}

	function returnFromJump() {
		jumpingToSource = false;
		open = true;
	}

	/** Unconditionally clears session, resets jumpingToSource, increments sessionGen, and notifies host. */
	function clear() {
		sessionGen++;
		const oldSession = session?.sessionId;
		open = false;
		session = null;
		storyId = null;
		question = "";
		cutoffSeq = null;
		cutoffSummary = null;
		searchResult = null;
		preview = null;
		selectedIds = [];
		loading = false;
		previewLoading = false;
		sending = false;
		activeTaskId = null;
		activeTaskVersion = null;
		activeRequestId = null;
		answer = null;
		errorMessage = null;
		jumpingToSource = false;
		if (oldSession && !deps.isRemote()) {
			void commands.storyAssistantClearV1(oldSession).catch(() => {});
		}
	}

	return {
		get open() {
			return open;
		},
		get session() {
			return session;
		},
		get storyId() {
			return storyId;
		},
		get question() {
			return question;
		},
		set question(v: string) {
			if (question !== v && !sending) {
				question = v;
				resetResults();
			}
		},
		get includeMemories() {
			return includeMemories;
		},
		get cutoffSeq() {
			return cutoffSeq;
		},
		get cutoffSummary() {
			return cutoffSummary;
		},
		get searchResult() {
			return searchResult;
		},
		get preview() {
			return preview;
		},
		get selectedIds() {
			return selectedIds;
		},
		get loading() {
			return loading;
		},
		get previewLoading() {
			return previewLoading;
		},
		get sending() {
			return sending;
		},
		get activeTaskId() {
			return activeTaskId;
		},
		get answer() {
			return answer;
		},
		get error() {
			return errorMessage;
		},
		get jumpingToSource() {
			return jumpingToSource;
		},
		get sessionGen() {
			return sessionGen;
		},
		openForStory,
		setCutoff,
		setIncludeMemories,
		runSearch,
		refreshPreview,
		toggleEvidence,
		startAnswer,
		checkTaskCompletion,
		cancelAnswer,
		beginSourceJump,
		returnFromJump,
		clear,
	};
}

export type AssistantState = ReturnType<typeof createAssistant>;
export type AssistantEvidence = Evidence;
