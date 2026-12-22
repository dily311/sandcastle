import type {
	AppendEventInputV1_Deserialize as AppendEventInput,
	BudgetSnapshotV1_Serialize as BudgetSnapshot,
	ContextPlanInputV1 as ContextPlanInput,
	ContextPlanResultV1 as ContextPlanResult,
	CreatePersonInputV1_Deserialize as CreatePersonInput,
	CreateStoryInputV1_Deserialize as CreateStoryInput,
	DeleteTargetKindV1 as DeleteTargetKind,
	EventRecordV1_Serialize as EventRecord,
	ForkStoryInputV1 as ForkStoryInput,
	MemoryItemKindV1 as MemoryItemKind,
	MemoryMutationActionV1 as MemoryMutationAction,
	MemorySnapshotV1_Serialize as MemorySnapshot,
	MutateEventInputV1 as MutateEventInput,
	PersonRecordV1_Serialize as PersonRecord,
	ProviderProfileV1 as ProviderProfile,
	SecretStatusV1 as SecretStatus,
	SetBudgetPolicyInputV1_Deserialize as SetBudgetPolicyInput,
	SetClockInputV1_Deserialize as SetClockInput,
	StoryRecordV1_Serialize as StoryRecord,
	StoryTimelineV1_Serialize as StoryTimeline,
	UpsertBeliefInputV1_Deserialize as UpsertBeliefInput,
	UpsertProviderProfileInputV1_Deserialize as UpsertProviderProfileInput,
	UpsertShortTermNoteInputV1_Deserialize as UpsertShortTermNoteInput,
	UpsertWorldFactInputV1_Deserialize as UpsertWorldFactInput,
} from "$/lib/bindings";
import type { TaskTransport } from "$/lib/ipc/transport";

export function normalizeOptional(value: string | null | undefined): string | null {
	if (value === null || value === undefined) return null;
	const trimmed = value.trim();
	return trimmed.length > 0 ? trimmed : null;
}

export function normalizeIdList(values: string[] | null | undefined): string[] | null {
	if (!values) return null;
	const cleaned = values.map(v => v.trim()).filter(Boolean);
	return cleaned.length > 0 ? cleaned : null;
}

export function parseCsvIds(raw: string): string[] {
	return raw
		.split(",")
		.map(s => s.trim())
		.filter(Boolean);
}

function parseError(error: unknown): { code: string | null; message: string } {
	if (error && typeof error === "object" && "message" in error) {
		const code = "code" in error && typeof error.code === "string" ? error.code : null;
		const msg = String(error.message);
		return { code, message: code ? `${code} · ${msg}` : msg };
	}
	return { code: null, message: String(error) };
}

export function createPhase1Store({ commands }: TaskTransport) {
	// Story & CoW state
	let people = $state.raw<PersonRecord[]>([]);
	let stories = $state.raw<StoryRecord[]>([]);
	let activeStoryId = $state("");
	let includeDeleted = $state(false);
	let timeline = $state.raw<StoryTimeline | null>(null);
	let timelineChannel = $state("");
	let timelineViewerFilter = $state("");
	let searchQuery = $state("");
	let searchResults = $state.raw<EventRecord[]>([]);
	let storyBusy = $state(false);
	let storyNotice = $state("");
	let storyError = $state("");

	// Memory state
	let memorySnapshot = $state.raw<MemorySnapshot | null>(null);
	let memoryViewerFilter = $state("");
	let groupSecretFilter = $state(false);
	let includeInactiveMemory = $state(false);
	let memoryBusy = $state(false);
	let memoryNotice = $state("");
	let memoryError = $state("");

	// Provider / Secret / Budget / Context Planner state (ZERO raw secrets stored here!)
	let profiles = $state.raw<ProviderProfile[]>([]);
	let budget = $state.raw<BudgetSnapshot | null>(null);
	let lastSecretStatus = $state.raw<SecretStatus | null>(null);
	let contextPlan = $state.raw<ContextPlanResult | null>(null);
	let contextPlanError = $state("");
	let providerBusy = $state(false);
	let providerNotice = $state("");
	let providerError = $state("");

	// Shared availability tracking
	let storyUnavailable = $state(false);

	function recordStoryError(error: unknown): string {
		const parsed = parseError(error);
		if (parsed.code === "STORY_STORE_UNAVAILABLE") storyUnavailable = true;
		return parsed.message;
	}

	async function refreshStoryState(targetStoryId?: string) {
		storyBusy = true;
		storyError = "";
		try {
			const [nextPeople, nextStories] = await Promise.all([
				commands.storyListPeopleV1(includeDeleted),
				commands.storyListV1(includeDeleted),
			]);
			storyUnavailable = false;
			people = nextPeople;
			stories = nextStories;
			const desiredId = normalizeOptional(targetStoryId) ?? normalizeOptional(activeStoryId) ?? nextStories[0]?.id ?? "";
			activeStoryId = desiredId;
			if (desiredId) {
				await refreshTimeline(desiredId);
			} else {
				timeline = null;
			}
		} catch (error) {
			storyError = recordStoryError(error);
		} finally {
			storyBusy = false;
		}
	}

	async function refreshTimeline(storyId: string = activeStoryId) {
		const id = normalizeOptional(storyId);
		if (!id) {
			timeline = null;
			return;
		}
		storyError = "";
		try {
			timeline = await commands.storyTimelineV1(
				id,
				normalizeOptional(timelineChannel),
				normalizeIdList(parseCsvIds(timelineViewerFilter)),
				200,
			);
			storyUnavailable = false;
			activeStoryId = id;
		} catch (error) {
			storyError = recordStoryError(error);
		}
	}

	async function createPerson(input: CreatePersonInput) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const created = await commands.storyCreatePersonV1({
				...input,
				id: normalizeOptional(input.id),
				cardJson: normalizeOptional(input.cardJson),
				metaJson: normalizeOptional(input.metaJson),
			});
			storyNotice = `Created person ${created.id}`;
			await refreshStoryState();
			return created;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function createStory(input: CreateStoryInput) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const created = await commands.storyCreateV1({
				...input,
				id: normalizeOptional(input.id),
				personaId: normalizeOptional(input.personaId),
				metaJson: normalizeOptional(input.metaJson),
			});
			storyNotice = `Created story ${created.id}`;
			await refreshStoryState(created.id);
			return created;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function appendEvent(input: AppendEventInput) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const created = await commands.storyAppendEventV1({
				...input,
				storyId: input.storyId.trim(),
				uid: normalizeOptional(input.uid),
				actorId: normalizeOptional(input.actorId),
				place: normalizeOptional(input.place),
				atMs: normalizeOptional(input.atMs),
				metaJson: normalizeOptional(input.metaJson),
				audienceIds: input.audienceIds.map(s => s.trim()).filter(Boolean),
			});
			storyNotice = `Appended event #${created.seq} to ${created.storyId}`;
			await refreshTimeline(created.storyId);
			return created;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function mutateEvent(input: MutateEventInput) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const mutated = await commands.storyMutateEventV1({
				storyId: input.storyId.trim(),
				seq: input.seq.trim(),
				mutation: input.mutation,
			});
			storyNotice = `Mutated event #${mutated.seq} (${input.mutation.op}) on ${mutated.storyId}`;
			await refreshStoryState(mutated.storyId);
			return mutated;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function forkStory(input: ForkStoryInput) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const forked = await commands.storyForkV1({
				parentStoryId: input.parentStoryId.trim(),
				forkSeq: input.forkSeq.trim(),
				title: input.title.trim(),
			});
			storyNotice = `Forked ${forked.id} from ${forked.parentId}@${forked.forkSeq}`;
			await refreshStoryState(forked.id);
			return forked;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function searchEvents(query: string = searchQuery, storyId: string = activeStoryId) {
		storyError = "";
		searchQuery = query;
		const id = normalizeOptional(storyId);
		if (!id) {
			searchResults = [];
			return [];
		}
		try {
			searchResults = await commands.storySearchV1(
				id,
				query.trim(),
				normalizeIdList(parseCsvIds(timelineViewerFilter)),
				100,
			);
			storyUnavailable = false;
			return searchResults;
		} catch (error) {
			storyError = recordStoryError(error);
			return [];
		}
	}

	async function setClock(input: SetClockInput) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const clock = await commands.storySetClockV1({
				storyId: input.storyId.trim(),
				driver: input.driver ?? null,
				clockAtMs: normalizeOptional(input.clockAtMs),
				paused: input.paused ?? null,
				storyCapHours: input.storyCapHours ?? null,
				clearStoryCap: input.clearStoryCap ?? null,
			});
			storyNotice = `Updated clock for ${clock.storyId} (${clock.driver})`;
			await refreshStoryState(clock.storyId);
			return clock;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function softDelete(targetKind: DeleteTargetKind, ...targetIds: string[]) {
		storyBusy = true;
		storyError = "";
		storyNotice = "";
		try {
			const result = await commands.storySoftDeleteV1(targetKind, targetIds.map(id => id.trim()));
			storyNotice = `Soft-deleted ${result.targetKind} ${result.targetIds.join(", ")}`;
			await refreshStoryState();
			return result;
		} catch (error) {
			storyError = recordStoryError(error);
			return null;
		} finally {
			storyBusy = false;
		}
	}

	async function refreshMemory(storyId: string = activeStoryId) {
		const id = normalizeOptional(storyId);
		if (!id) {
			memorySnapshot = null;
			return null;
		}
		memoryBusy = true;
		memoryError = "";
		try {
			memorySnapshot = await commands.memoryListV1({
				storyId: id,
				viewerIds: normalizeIdList(parseCsvIds(memoryViewerFilter)),
				groupSecretFilter,
				includeInactive: includeInactiveMemory,
			});
			storyUnavailable = false;
			return memorySnapshot;
		} catch (error) {
			memoryError = recordStoryError(error);
			return null;
		} finally {
			memoryBusy = false;
		}
	}

	async function upsertShortTerm(input: UpsertShortTermNoteInput) {
		memoryBusy = true;
		memoryError = "";
		memoryNotice = "";
		try {
			const note = await commands.memoryUpsertShortTermV1({
				...input,
				storyId: input.storyId.trim(),
				originSeq: normalizeOptional(input.originSeq),
				witnessIds: normalizeIdList(input.witnessIds),
				pinned: input.pinned ?? null,
			});
			memoryNotice = `Upserted short-term note ${note.id} (${note.noteKey})`;
			await refreshMemory(note.storyId);
			return note;
		} catch (error) {
			memoryError = recordStoryError(error);
			return null;
		} finally {
			memoryBusy = false;
		}
	}

	async function upsertWorldFact(input: UpsertWorldFactInput) {
		memoryBusy = true;
		memoryError = "";
		memoryNotice = "";
		try {
			const fact = await commands.memoryUpsertWorldFactV1({
				...input,
				storyId: input.storyId.trim(),
				status: input.status ?? null,
				originSeq: normalizeOptional(input.originSeq),
				storyDate: normalizeOptional(input.storyDate),
				volatile: input.volatile ?? null,
				witnessIds: normalizeIdList(input.witnessIds),
			});
			memoryNotice = `Upserted world fact ${fact.id} (${fact.factKey})`;
			await refreshMemory(fact.storyId);
			return fact;
		} catch (error) {
			memoryError = recordStoryError(error);
			return null;
		} finally {
			memoryBusy = false;
		}
	}

	async function upsertBelief(input: UpsertBeliefInput) {
		memoryBusy = true;
		memoryError = "";
		memoryNotice = "";
		try {
			const belief = await commands.memoryUpsertBeliefV1({
				...input,
				storyId: input.storyId.trim(),
				ownerId: input.ownerId.trim(),
				originFactId: normalizeOptional(input.originFactId),
				originSeq: normalizeOptional(input.originSeq),
			});
			memoryNotice = `Upserted belief ${belief.id} (${belief.ownerId}:${belief.topicKey})`;
			await refreshMemory(belief.storyId);
			return belief;
		} catch (error) {
			memoryError = recordStoryError(error);
			return null;
		} finally {
			memoryBusy = false;
		}
	}

	async function mutateMemoryItem(storyId: string, kind: MemoryItemKind, itemId: string, action: MemoryMutationAction) {
		memoryBusy = true;
		memoryError = "";
		memoryNotice = "";
		try {
			const result = await commands.memoryMutateItemV1({
				storyId: storyId.trim(),
				kind,
				itemId: itemId.trim(),
				action,
			});
			memoryNotice = `Mutated ${result.kind} → ${result.newItemId} (status: ${result.effectiveStatus})`;
			await refreshMemory(result.storyId);
			return result;
		} catch (error) {
			memoryError = recordStoryError(error);
			return null;
		} finally {
			memoryBusy = false;
		}
	}

	async function refreshProviderState() {
		providerBusy = true;
		providerError = "";
		try {
			const [nextProfiles, nextBudget] = await Promise.all([
				commands.providerListProfilesV1(),
				commands.providerGetBudgetV1(),
			]);
			storyUnavailable = false;
			profiles = nextProfiles;
			budget = nextBudget;
		} catch (error) {
			providerError = recordStoryError(error);
		} finally {
			providerBusy = false;
		}
	}

	async function upsertProfile(input: UpsertProviderProfileInput) {
		providerBusy = true;
		providerError = "";
		providerNotice = "";
		try {
			const profile = await commands.providerUpsertProfileV1({
				...input,
				id: normalizeOptional(input.id),
				// Empty string is the canonical baseUrl default for built-in providers.
				baseUrl: (input.baseUrl ?? "").trim(),
			});
			providerNotice = `Saved profile ${profile.id} (baseUrl: ${JSON.stringify(profile.baseUrl)})`;
			await refreshProviderState();
			return profile;
		} catch (error) {
			providerError = recordStoryError(error);
			return null;
		} finally {
			providerBusy = false;
		}
	}

	async function setSecret(profileId: string, secret: string | null) {
		providerBusy = true;
		providerError = "";
		providerNotice = "";
		try {
			const normalized = normalizeOptional(secret);
			const status = await commands.providerSetSecretV1(profileId.trim(), normalized);
			lastSecretStatus = status;
			providerNotice = status.hasSecret
				? `Secret stored for ${status.profileId} (hasSecret=true)`
				: `Secret cleared for ${status.profileId} (hasSecret=false)`;
			await refreshProviderState();
			return status;
		} catch (error) {
			providerError = recordStoryError(error);
			return null;
		} finally {
			providerBusy = false;
		}
	}

	async function setBudgetPolicy(input: SetBudgetPolicyInput) {
		providerBusy = true;
		providerError = "";
		providerNotice = "";
		try {
			const policy = await commands.providerSetBudgetPolicyV1({
				autoPaidEnabled: input.autoPaidEnabled,
				dailyLimitMicrousd: normalizeOptional(input.dailyLimitMicrousd),
				monthlyLimitMicrousd: normalizeOptional(input.monthlyLimitMicrousd),
			});
			providerNotice = `Budget policy updated (autoPaid=${String(policy.autoPaidEnabled)})`;
			await refreshProviderState();
			return policy;
		} catch (error) {
			providerError = recordStoryError(error);
			return null;
		} finally {
			providerBusy = false;
		}
	}

	async function planContext(input: ContextPlanInput) {
		contextPlanError = "";
		providerNotice = "";
		try {
			const result = await commands.providerPlanContextV1(input);
			storyUnavailable = false;
			contextPlan = result;
			providerNotice = `Planned ${result.totalAllocatedTokens}/${result.availableTokens} tokens`;
			return result;
		} catch (error) {
			contextPlan = null;
			contextPlanError = recordStoryError(error);
			return null;
		}
	}

	return {
		// Shared
		get storyUnavailable() { return storyUnavailable; },

		// Story & CoW
		get people() { return people; },
		get stories() { return stories; },
		get activeStoryId() { return activeStoryId; },
		set activeStoryId(v: string) { activeStoryId = v; },
		get includeDeleted() { return includeDeleted; },
		set includeDeleted(v: boolean) { includeDeleted = v; },
		get timeline() { return timeline; },
		get timelineChannel() { return timelineChannel; },
		set timelineChannel(v: string) { timelineChannel = v; },
		get timelineViewerFilter() { return timelineViewerFilter; },
		set timelineViewerFilter(v: string) { timelineViewerFilter = v; },
		get searchQuery() { return searchQuery; },
		set searchQuery(v: string) { searchQuery = v; },
		get searchResults() { return searchResults; },
		get storyBusy() { return storyBusy; },
		get storyNotice() { return storyNotice; },
		get storyError() { return storyError; },
		refreshStoryState,
		refreshTimeline,
		createPerson,
		createStory,
		appendEvent,
		mutateEvent,
		forkStory,
		searchEvents,
		setClock,
		softDelete,

		// Memory
		get memorySnapshot() { return memorySnapshot; },
		get memoryViewerFilter() { return memoryViewerFilter; },
		set memoryViewerFilter(v: string) { memoryViewerFilter = v; },
		get groupSecretFilter() { return groupSecretFilter; },
		set groupSecretFilter(v: boolean) { groupSecretFilter = v; },
		get includeInactiveMemory() { return includeInactiveMemory; },
		set includeInactiveMemory(v: boolean) { includeInactiveMemory = v; },
		get memoryBusy() { return memoryBusy; },
		get memoryNotice() { return memoryNotice; },
		get memoryError() { return memoryError; },
		refreshMemory,
		upsertShortTerm,
		upsertWorldFact,
		upsertBelief,
		mutateMemoryItem,

		// Provider / Secret / Budget / Planner
		get profiles() { return profiles; },
		get budget() { return budget; },
		get lastSecretStatus() { return lastSecretStatus; },
		get contextPlan() { return contextPlan; },
		get contextPlanError() { return contextPlanError; },
		get providerBusy() { return providerBusy; },
		get providerNotice() { return providerNotice; },
		get providerError() { return providerError; },
		refreshProviderState,
		upsertProfile,
		setSecret,
		setBudgetPolicy,
		planContext,
	};
}

export type Phase1Store = ReturnType<typeof createPhase1Store>;
