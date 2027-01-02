import type {
	EntityAssetsInputV1_Deserialize as EntityAssets,
	CharacterBeliefV1_Serialize as CharacterBelief,
	CharacterMemoryV1 as CharacterMemory,
	ContextPlanInputV1 as ContextPlanInput,
	ContextPlanResultV1 as ContextPlanResult,
	CreateStoryInputV1_Deserialize as CreateStoryInput,
	EventRecordV1_Serialize as EventRecord,
	IpcErrorV1,
	MemoryItemKindV1 as MemoryItemKind,
	MemoryMutationResultV1 as MemoryMutationResult,
	MemorySnapshotV1_Serialize as MemorySnapshot,
	PersonKindV1 as PersonKind,
	PersonRecordV1_Serialize as PersonRecord,
	ProviderApiKeyV1 as ProviderApiKey,
	ProviderProfileV1_Deserialize as ProviderProfileFixture,
	ProviderProfileV1_Serialize as ProviderProfile,
	BudgetPolicyV1_Serialize as BudgetPolicy,
	BudgetSnapshotV1_Serialize as BudgetSnapshot,
	SharedBeliefProjectionV1 as SharedBeliefProjection,
	ShortTermNoteV1 as ShortTermNote,
	StoryClockSnapshotV1_Serialize as StoryClockSnapshot,
	StoryRecordV1_Serialize as StoryRecord,
	StoryTimelineV1_Serialize as StoryTimeline,
	WorldFactV1 as WorldFact,
	commands,
} from "$/lib/bindings";
import phase1Golden from "../../../plans/contracts/phase1-v1.fixtures.json?raw";

/** The device of the mock sync status. */
export const MOCK_DEVICE_ID = "dev-00000000-0000-4000-8000-000000000001";

export interface Phase1Fixtures {
	people: PersonRecord[];
	stories: StoryRecord[];
	timeline: StoryTimeline;
	memorySingleSpeaker: MemorySnapshot;
	memoryGroupFiltered: MemorySnapshot;
	memoryMutationResult: MemoryMutationResult;
	providerProfiles: ProviderProfileFixture[];
	budgetSnapshot: BudgetSnapshot;
	contextPlan: ContextPlanResult;
	errors: {
		storyStoreUnavailable: IpcErrorV1;
		contextLimitExceeded: IpcErrorV1;
		budgetExceeded: IpcErrorV1;
		paidCallDisabled: IpcErrorV1;
		forkSeqOutOfRange: IpcErrorV1;
	};
}

export const phase1Fixtures: Phase1Fixtures = JSON.parse(phase1Golden);

type Phase1Commands = Pick<
	typeof commands,
	| "storyCreatePersonV1"
	| "storyListPeopleV1"
	| "storyCreateV1"
	| "storyListV1"
	| "storyTimelinePageV1"
	| "storyUpdateV1"
	| "storyUpdatePersonV1"
	| "personSetAssetsV1"
	| "storySetAssetsV1"
	| "storyAppendEventV1"
	| "storyMutateEventV1"
	| "storyForkV1"
	| "storyTimelineV1"
	| "storyPreviewsV1"
	| "storyLengthsV1"
	| "storySearchV1"
	| "storySetClockV1"
	| "storySoftDeleteV1"
	| "memoryUpsertShortTermV1"
	| "memoryUpsertWorldFactV1"
	| "memoryUpsertBeliefV1"
	| "memoryListV1"
	| "memoryMutateItemV1"
	| "providerUpsertProfileV1"
	| "providerListProfilesV1"
	| "providerSetSecretV1"
	| "providerAddApiKeyV1"
	| "providerRenameApiKeyV1"
	| "providerDeleteApiKeyV1"
	| "providerSelectApiKeyV1"
	| "providerGetBudgetV1"
	| "providerSetBudgetPolicyV1"
	| "providerPlanContextV1"
>;

interface LineageEntry {
	storyId: string;
	depth: number;
	uptoSeq: bigint | null;
	uptoRev: bigint | null;
}

interface MemoryInvalidation {
	memoryKind: MemoryItemKind;
	memoryId: string;
	storyId: string;
	createdRev: string;
	sourceEventSeq: string;
}

const nowMs = () => Date.now().toString();
const nextBig = (value: string) => (BigInt(value) + 1n).toString();
const minOpt = (a: bigint | null, b: bigint | null): bigint | null => {
	if (a === null) return b;
	if (b === null) return a;
	return a < b ? a : b;
};

function normOpt(value: string | null | undefined): string | null {
	if (value === null || value === undefined) return null;
	const trimmed = value.trim();
	return trimmed.length > 0 ? trimmed : null;
}

function requireText(value: string | null | undefined, field: string): string {
	const trimmed = (value ?? "").trim();
	if (!trimmed) {
		throw { code: "VALIDATION_ERROR", message: `${field} must not be empty`, retryable: false } satisfies IpcErrorV1;
	}
	return trimmed;
}

function parseNonNegativeBigInt(raw: string | null, field: string): bigint | null {
	if (raw === null) return null;
	if (!/^\d+$/.test(raw)) {
		throw { code: "VALIDATION_ERROR", message: `${field} must be a non-negative integer string`, retryable: false } satisfies IpcErrorV1;
	}
	return BigInt(raw);
}

function intersectWitnesses(allowed: string[], requested: string[] | null | undefined): string[] {
	const cleaned = requested?.map(s => s.trim()).filter(Boolean);
	if (!cleaned || cleaned.length === 0) return [...new Set(allowed)];
	const allowSet = new Set(allowed);
	return [...new Set(cleaned.filter(id => allowSet.has(id)))];
}

function computeClock(story: StoryRecord, nowRealMs: bigint = BigInt(Date.now())): StoryClockSnapshot {
	const c = story.clock;
	if (c.driver !== "realtime" || c.paused || !c.anchorRealAtMs) {
		return {
			...c,
			effectiveClockAtMs: c.storedClockAtMs,
			capExceeded: false,
		};
	}
	const anchor = BigInt(c.anchorRealAtMs);
	const stored = BigInt(c.storedClockAtMs);
	const rawDelta = nowRealMs > anchor ? nowRealMs - anchor : 0n;
	const capHours = c.storyCapHours ?? 0;
	if (capHours > 0) {
		const capMs = BigInt(capHours) * 3_600_000n;
		if (rawDelta > capMs) {
			return {
				...c,
				effectiveClockAtMs: (stored + capMs).toString(),
				capExceeded: true,
			};
		}
	}
	return {
		...c,
		effectiveClockAtMs: (stored + rawDelta).toString(),
		capExceeded: false,
	};
}

export function planFourBuckets(input: ContextPlanInput): ContextPlanResult {
	const maxContext = Math.max(0, Math.floor(input.maxContextTokens));
	const maxOutput = Math.max(0, Math.floor(input.maxOutputTokens));
	const availableTokens = Math.max(0, maxContext - maxOutput);
	const mandatoryTokens = Math.max(0, Math.floor(input.staticSystemTokens)) + Math.max(0, Math.floor(input.currentUserInputTokens));
	const pinnedTokens = Math.max(0, Math.floor(input.pinnedMemoryTokens));

	if (mandatoryTokens > availableTokens || mandatoryTokens + pinnedTokens > availableTokens) {
		throw structuredClone(phase1Fixtures.errors.contextLimitExceeded);
	}

	const remaining = availableTokens - mandatoryTokens;
	const bucket1UsedTokens = Math.min(
		remaining,
		pinnedTokens + Math.max(0, Math.floor(input.activeShortTermTokens)) + Math.max(0, Math.floor(input.recentKTokens)),
	);
	const afterB1 = remaining - bucket1UsedTokens;
	const bucket2DynamicBudget = Math.min(2500, Math.floor((afterB1 * 20) / 100));
	const bucket3Zone1SummaryBudget = Math.min(4000, Math.floor((afterB1 * 25) / 100));
	const bucket4Zone1HistoryBudget = afterB1 - bucket2DynamicBudget - bucket3Zone1SummaryBudget;

	return {
		availableTokens,
		mandatoryTokens,
		bucket1UsedTokens,
		bucket2DynamicBudget,
		bucket3Zone1SummaryBudget,
		bucket4Zone1HistoryBudget,
		totalAllocatedTokens: mandatoryTokens + bucket1UsedTokens + bucket2DynamicBudget + bucket3Zone1SummaryBudget + bucket4Zone1HistoryBudget,
	};
}

export interface Phase1MockContext {
	trashPerson: (id: string, restore: boolean) => void;
	imageReferences: (includeDeleted: boolean) => string;
	handlers: Phase1Commands;
	getPerson: (personId: string) => PersonRecord | undefined;
	addInternalPerson: (input: {
		id?: string | null;
		kind: PersonKind;
		name: string;
		cardJson?: string | null;
		metaJson?: string | null;
	}) => PersonRecord;
	getStory: (storyId: string) => StoryRecord | undefined;
	addInternalStory: (input: CreateStoryInput) => StoryRecord;
	bumpStoryCacheEpoch: (storyId: string) => string;
	getEffectiveEvent: (storyId: string, seqStr: string) => EventRecord | null;
	updateInternalEventSwipe: (storyId: string, seqStr: string, body: string, metaJson: string) => EventRecord;
	getTimelineSnapshot: (storyId: string) => StoryTimeline;
	getProfile: (profileId: string) => ProviderProfile | undefined;
	removeProfile: (profileId: string) => void;
	hasSecret: (profileId: string) => boolean;
	tipSeqOf: (storyId: string) => bigint;
	setEventMeta: (storyId: string, seq: string, metaJson: string) => void;
	appendInternalEvent: (input: {
		storyId: string;
		uid: string;
		channel: string;
		kind: string;
		actorId: string | null;
		body: string;
		audienceIds: string[];
		metaJson?: string;
		place?: string | null;
	}) => EventRecord;
}

export function createPhase1MockState(requireReady: () => void): Phase1MockContext {
	const databaseId = phase1Fixtures.timeline.databaseId;
	let revision = BigInt(phase1Fixtures.timeline.revision);
	let serial = 0;

	const people: PersonRecord[] = structuredClone(phase1Fixtures.people);
	const stories: StoryRecord[] = structuredClone(phase1Fixtures.stories);
	const events: EventRecord[] = structuredClone(phase1Fixtures.timeline.events);
	const shortTermNotes: ShortTermNote[] = structuredClone(phase1Fixtures.memorySingleSpeaker.shortTermNotes);
	const worldFacts: WorldFact[] = structuredClone(phase1Fixtures.memorySingleSpeaker.worldFacts);
	const beliefs: CharacterBelief[] = [
		...structuredClone(phase1Fixtures.memorySingleSpeaker.beliefs),
		// Seed a matching non-private belief for Minji (without Yuna's secret detail)
		// so groupSecretFilter=true with [person-yuna, person-minji] yields the golden sharedBelief.
		{
			id: "cb-minji-1",
			storyId: "story-root",
			ownerId: "person-minji",
			topicKey: "bookstore_time",
			value: "5pm",
			detail: "",
			sourceKind: "heard",
			originFactId: null,
			originSeq: "1",
			createdRev: "5",
			isPrivate: false,
			status: "active",
			pinned: false,
			userOverride: false,
			suppressed: false,
		},
	];
	const characterMemories: CharacterMemory[] = structuredClone(phase1Fixtures.memorySingleSpeaker.characterMemories);
	const invalidations: MemoryInvalidation[] = [];

	const secrets = new Map<string, string>();
	const keySecrets = new Map<string, Map<string, string>>();
	const profiles: ProviderProfile[] = structuredClone(phase1Fixtures.providerProfiles).map(p => {
		const apiKeys: ProviderApiKey[] = p.apiKeys ? structuredClone(p.apiKeys) : [];
		if (p.hasSecret && apiKeys.length === 0) {
			apiKeys.push({
				id: p.id,
				profileId: p.id,
				label: "",
				isActive: true,
				sortOrder: 0,
				createdAtMs: p.createdAtMs,
				updatedAtMs: p.updatedAtMs,
			});
			keySecrets.set(p.id, new Map([[p.id, "fixture-secret"]]));
			secrets.set(p.id, "fixture-secret");
		}
		const active = apiKeys.find(k => k.isActive) ?? null;
		return {
			...p,
			apiKeys,
			activeKeyId: active?.id ?? null,
			hasSecret: active !== null,
		};
	});
	const budget: BudgetSnapshot = structuredClone(phase1Fixtures.budgetSnapshot);

	const bumpRevision = () => {
		revision += 1n;
		return revision.toString();
	};
	const nextId = (prefix: string) => `${prefix}-new-${++serial}`;

	function getStory(storyId: string): StoryRecord {
		const story = stories.find(s => s.id === storyId);
		if (!story) {
			throw { code: "STORY_NOT_FOUND", message: `Story ${storyId} not found`, retryable: false } satisfies IpcErrorV1;
		}
		return story;
	}

	function lineageOf(storyId: string): LineageEntry[] {
		const chain: LineageEntry[] = [];
		let current: StoryRecord | undefined = getStory(storyId);
		let depth = 0;
		let uptoSeq: bigint | null = null;
		let uptoRev: bigint | null = null;
		const seen = new Set<string>();
		while (current && !seen.has(current.id)) {
			seen.add(current.id);
			chain.push({ storyId: current.id, depth, uptoSeq, uptoRev });
			if (!current.parentId) break;
			uptoSeq = minOpt(uptoSeq, current.forkSeq !== null ? BigInt(current.forkSeq) : null);
			uptoRev = minOpt(uptoRev, current.forkRevision !== null ? BigInt(current.forkRevision) : null);
			current = stories.find(s => s.id === current?.parentId);
			depth += 1;
		}
		return chain;
	}

	function resolveEvents(storyId: string): EventRecord[] {
		const line = lineageOf(storyId);
		const winners = new Map<string, { depth: number; event: EventRecord }>();
		for (const entry of line) {
			for (const ev of events) {
				if (ev.ownerStoryId !== entry.storyId) continue;
				const seq = BigInt(ev.seq);
				if (entry.uptoSeq !== null && seq > entry.uptoSeq) continue;
				const existing = winners.get(ev.seq);
				if (!existing || entry.depth < existing.depth) {
					winners.set(ev.seq, {
						depth: entry.depth,
						event: { ...structuredClone(ev), storyId },
					});
				}
			}
		}
		return [...winners.values()]
			.sort((a, b) => (BigInt(a.event.seq) < BigInt(b.event.seq) ? -1 : BigInt(a.event.seq) > BigInt(b.event.seq) ? 1 : 0))
			.map(v => v.event);
	}

	function tipSeqOf(storyId: string): bigint {
		const story = getStory(storyId);
		let maxSeq = story.forkSeq !== null ? BigInt(story.forkSeq) : 0n;
		for (const ev of events) {
			if (ev.ownerStoryId === storyId) {
				const seq = BigInt(ev.seq);
				if (seq > maxSeq) maxSeq = seq;
			}
		}
		return maxSeq;
	}

	function findEffectiveEvent(storyId: string, seqStr: string): EventRecord | null {
		const target = BigInt(seqStr);
		return resolveEvents(storyId).find(e => BigInt(e.seq) === target && !e.deleted && !e.purged) ?? null;
	}

	function isInvalidated(kind: MemoryItemKind, id: string, line: LineageEntry[]): boolean {
		for (const inv of invalidations) {
			if (inv.memoryKind !== kind || inv.memoryId !== id) continue;
			const entry = line.find(l => l.storyId === inv.storyId);
			if (!entry) continue;
			const revOk = entry.uptoRev === null || BigInt(inv.createdRev) <= entry.uptoRev;
			const seqOk = entry.uptoSeq === null || BigInt(inv.sourceEventSeq) <= entry.uptoSeq;
			if (revOk && seqOk) return true;
		}
		return false;
	}

	function resolveWinningVersions<T extends { id: string; storyId: string; originSeq: string; createdRev: string; userOverride: boolean; status: string }>(
		rows: T[],
		line: LineageEntry[],
		kind: MemoryItemKind,
		keyOf: (row: T) => string,
	): T[] {
		const lineMap = new Map(line.map(l => [l.storyId, l]));
		const best = new Map<string, { depth: number; rev: bigint; row: T }>();
		for (const row of rows) {
			const entry = lineMap.get(row.storyId);
			if (!entry) continue;
			const origin = BigInt(row.originSeq);
			const rev = BigInt(row.createdRev);
			if (entry.uptoSeq !== null && origin > entry.uptoSeq) continue;
			if (entry.uptoRev !== null && rev > entry.uptoRev) continue;
			const key = keyOf(row);
			const current = best.get(key);
			if (!current || entry.depth < current.depth || (entry.depth === current.depth && rev > current.rev)) {
				best.set(key, { depth: entry.depth, rev, row });
			}
		}
		return [...best.values()].map(({ row }) => {
			const cloned = structuredClone(row);
			if (!cloned.userOverride && isInvalidated(kind, cloned.id, line)) {
				cloned.status = (kind === "short_term_note" ? "expired" : "stale") as T["status"];
			}
			return cloned;
		});
	}

	function recordInvalidations(branchId: string, seqStr: string, newRev: string) {
		const lineSet = new Set(lineageOf(branchId).map(l => l.storyId));
		const seq = BigInt(seqStr);
		for (const note of shortTermNotes) {
			if (lineSet.has(note.storyId) && BigInt(note.originSeq) === seq && !note.userOverride && note.status !== "expired") {
				invalidations.push({ memoryKind: "short_term_note", memoryId: note.id, storyId: branchId, createdRev: newRev, sourceEventSeq: seqStr });
			}
		}
		for (const fact of worldFacts) {
			if (lineSet.has(fact.storyId) && BigInt(fact.originSeq) === seq && !fact.userOverride && fact.status !== "stale") {
				invalidations.push({ memoryKind: "world_fact", memoryId: fact.id, storyId: branchId, createdRev: newRev, sourceEventSeq: seqStr });
			}
		}
		for (const belief of beliefs) {
			if (lineSet.has(belief.storyId) && BigInt(belief.originSeq) === seq && !belief.userOverride && belief.status !== "stale") {
				invalidations.push({ memoryKind: "character_belief", memoryId: belief.id, storyId: branchId, createdRev: newRev, sourceEventSeq: seqStr });
			}
		}
		for (const mem of characterMemories) {
			if (lineSet.has(mem.storyId) && BigInt(mem.originSeq) === seq && !mem.userOverride && mem.status !== "stale") {
				invalidations.push({ memoryKind: "character_memory", memoryId: mem.id, storyId: branchId, createdRev: newRev, sourceEventSeq: seqStr });
			}
		}
	}

	function syncProfileKeys(p: ProviderProfile) {
		p.apiKeys.sort((a, b) => a.sortOrder - b.sortOrder || Number(BigInt(a.createdAtMs) - BigInt(b.createdAtMs)) || a.id.localeCompare(b.id));
		const active = p.apiKeys.find(k => k.isActive) ?? null;
		p.activeKeyId = active?.id ?? null;
		const pool = keySecrets.get(p.id);
		const activeSecret = active && pool ? pool.get(active.id) : undefined;
		if (active && activeSecret !== undefined) {
			secrets.set(p.id, activeSecret);
			p.hasSecret = true;
		} else {
			secrets.delete(p.id);
			p.hasSecret = false;
		}
	}

	function profileView(p: ProviderProfile): ProviderProfile {
		syncProfileKeys(p);
		return { ...structuredClone(p), hasSecret: secrets.has(p.id) };
	}

	function appendInternalEvent(input: {
		storyId: string;
		uid: string;
		channel: string;
		kind: string;
		actorId: string | null;
		body: string;
		audienceIds: string[];
		metaJson?: string;
		place?: string | null;
	}): EventRecord {
		const storyId = input.storyId;
		getStory(storyId);
		const seq = (tipSeqOf(storyId) + 1n).toString();
		const actorId = normOpt(input.actorId);
		const actorName = actorId ? people.find(p => p.id === actorId)?.name ?? null : null;
		const ts = nowMs();
		const ev: EventRecord = {
			storyId,
			ownerStoryId: storyId,
			seq,
			uid: input.uid,
			originUid: null,
			atMs: ts,
			realAtMs: ts,
			channel: input.channel,
			kind: input.kind,
			actorId,
			actorName,
			place: input.place ?? null,
			body: input.body,
			audienceIds: [...new Set(input.audienceIds.map(id => id.trim()).filter(Boolean))],
			metaJson: normOpt(input.metaJson) ?? "{}",
			deleted: false,
			purged: false,
			rev: "1",
		};
		events.push(ev);
		bumpRevision();
		return structuredClone(ev);
	}

	function createInternalPerson(input: {
		id?: string | null;
		kind: PersonKind;
		name: string;
		cardJson?: string | null;
		metaJson?: string | null;
	}): PersonRecord {
		const name = requireText(input.name, "name");
		const id = normOpt(input.id) ?? nextId("person");
		if (people.some(p => p.id === id)) {
			throw { code: "VALIDATION_ERROR", message: `Person ${id} already exists`, retryable: false } satisfies IpcErrorV1;
		}
		const ts = nowMs();
		const person: PersonRecord = {
			id,
			kind: input.kind,
			name,
			cardJson: normOpt(input.cardJson) ?? "{}",
			metaJson: normOpt(input.metaJson) ?? "{}",
			deletedAtMs: null,
			createdAtMs: ts,
			updatedAtMs: ts,
		};
		people.push(person);
		bumpRevision();
		return structuredClone(person);
	}

	function createInternalStory(input: CreateStoryInput): StoryRecord {
		const title = requireText(input.title, "title");
		const id = normOpt(input.id) ?? nextId("story");
		if (stories.some(s => s.id === id)) {
			throw { code: "VALIDATION_ERROR", message: `Story ${id} already exists`, retryable: false } satisfies IpcErrorV1;
		}
		const ts = nowMs();
		const story: StoryRecord = {
			id,
			title,
			parentId: null,
			forkSeq: null,
			forkRevision: null,
			personaId: normOpt(input.personaId),
			clock: {
				storyId: id,
				driver: input.clockDriver,
				storedClockAtMs: input.initialClockAtMs,
				effectiveClockAtMs: input.initialClockAtMs,
				anchorRealAtMs: input.clockDriver === "realtime" ? ts : null,
				paused: false,
				storyCapHours: input.clockCapHours ?? null,
				capExceeded: false,
			},
			cacheEpoch: "1",
			metaJson: normOpt(input.metaJson) ?? "{}",
			deletedAtMs: null,
			purged: false,
			createdAtMs: ts,
			updatedAtMs: ts,
		};
		stories.push(story);
		bumpRevision();
		return structuredClone({ ...story, clock: computeClock(story) });
	}

	function bumpStoryCacheEpoch(storyId: string): string {
		const story = getStory(storyId);
		story.cacheEpoch = nextBig(story.cacheEpoch);
		story.updatedAtMs = nowMs();
		bumpRevision();
		return story.cacheEpoch;
	}

	function updateInternalEventSwipe(storyId: string, seqStr: string, body: string, metaJson: string): EventRecord {
		const story = getStory(storyId);
		const targetSeq = parseNonNegativeBigInt(requireText(seqStr, "seq"), "seq")!;
		const current = resolveEvents(storyId).find(e => BigInt(e.seq) === targetSeq && !e.deleted && !e.purged);
		if (!current) {
			throw { code: "EVENT_NOT_FOUND", message: `Event ${seqStr} not found on ${storyId}`, retryable: false } satisfies IpcErrorV1;
		}
		bumpRevision();
		const existingOwn = events.find(e => e.ownerStoryId === storyId && BigInt(e.seq) === targetSeq);
		const shadow: EventRecord = existingOwn ?? {
			...structuredClone(current),
			storyId,
			ownerStoryId: storyId,
			uid: nextId("evt-shadow"),
			originUid: current.originUid ?? current.uid,
		};
		shadow.body = body;
		shadow.metaJson = metaJson;
		shadow.rev = nextBig(current.rev);
		if (!existingOwn) events.push(shadow);
		story.cacheEpoch = nextBig(story.cacheEpoch);
		story.updatedAtMs = nowMs();
		return structuredClone({ ...shadow, storyId });
	}

	function getTimelineSnapshot(storyId: string): StoryTimeline {
		const story = getStory(storyId);
		return {
			story: structuredClone({ ...story, clock: computeClock(story) }),
			databaseId,
			revision: revision.toString(),
			events: structuredClone(resolveEvents(storyId).filter(e => !e.deleted && !e.purged)),
		};
	}

	function existing<T extends { id: string }>(rows: T[], id: string): T {
		const found = rows.find(r => r.id === id);
		if (!found) throw { code: "VALIDATION_ERROR", message: `${id} not found`, retryable: false } satisfies IpcErrorV1;
		return found;
	}
	function touched<T extends { updatedAtMs: string }>(row: T): T {
		row.updatedAtMs = nowMs();
		bumpRevision();
		return structuredClone(row);
	}
	function withAssets<T extends { metaJson: string }>(row: T, input: EntityAssets): T {
		const assets = {
			avatarBlobSha256: input.avatarBlobSha256 ?? null,
			backgroundBlobSha256: input.backgroundBlobSha256 ?? null,
			expressions: Object.fromEntries((input.expressions ?? []).map(e => [e.label, e.blobSha256])),
		};
		row.metaJson = JSON.stringify({ ...JSON.parse(row.metaJson), assets });
		return row;
	}

	const handlers: Phase1Commands = {
		storyCreatePersonV1: async input => {
			requireReady();
			const name = requireText(input.name, "name");
			const id = normOpt(input.id) ?? nextId("person");
			if (people.some(p => p.id === id)) {
				throw { code: "VALIDATION_ERROR", message: `Person ${id} already exists`, retryable: false } satisfies IpcErrorV1;
			}
			const ts = nowMs();
			const person: PersonRecord = {
				id,
				kind: input.kind,
				name,
				cardJson: normOpt(input.cardJson) ?? "{}",
				metaJson: normOpt(input.metaJson) ?? "{}",
				deletedAtMs: null,
				createdAtMs: ts,
				updatedAtMs: ts,
			};
			people.push(person);
			bumpRevision();
			return structuredClone(person);
		},

		storyUpdatePersonV1: async input => {
			requireReady();
			const person = existing(people, input.id);
			if (input.name) person.name = input.name;
			if (input.cardJson) person.cardJson = input.cardJson;
			if (input.metaJson) person.metaJson = input.metaJson;
			return touched(person);
		},
		storyUpdateV1: async input => {
			requireReady();
			const story = existing(stories, input.id);
			if (input.title) story.title = input.title;
			if (input.clearPersona) story.personaId = null;
			else if (input.personaId) story.personaId = input.personaId;
			const before = JSON.parse(story.metaJson) as { later?: Record<string, unknown>[] };
			if (input.metaJson) story.metaJson = input.metaJson;
			if (input.metaPatchJson) story.metaJson = JSON.stringify(Object.fromEntries(Object.entries({ ...JSON.parse(story.metaJson), ...JSON.parse(input.metaPatchJson) }).filter(([, value]) => value !== null)));
			// Like the engine: a new waiting message belongs to the persona, the room, and the device that wrote it.
			const meta = JSON.parse(story.metaJson) as { later?: Record<string, unknown>[] };
			if (Array.isArray(meta.later)) {
				meta.later = meta.later.map(entry => {
					const prev = before.later?.find(old => old.id === entry.id);
					if (prev) return { ...entry, personaId: prev.personaId, audienceIds: prev.audienceIds, ownerDeviceId: prev.ownerDeviceId };
					const to = Array.isArray(entry.to) ? entry.to.map(String) : [];
					return { ...entry, personaId: story.personaId, audienceIds: [...new Set([story.personaId, ...to])].sort(), ownerDeviceId: MOCK_DEVICE_ID };
				});
				story.metaJson = JSON.stringify(meta);
			}
			touched(story);
			return structuredClone({ ...story, clock: computeClock(story) });
		},
		personSetAssetsV1: async input => {
			requireReady();
			return touched(withAssets(existing(people, input.targetId), input));
		},
		storySetAssetsV1: async input => {
			requireReady();
			const story = withAssets(existing(stories, input.targetId), input);
			touched(story);
			return structuredClone({ ...story, clock: computeClock(story) });
		},
		storyListPeopleV1: async includeDeleted => {
			requireReady();
			return structuredClone(people.filter(p => includeDeleted || p.deletedAtMs === null));
		},

		storyCreateV1: async input => {
			requireReady();
			const title = requireText(input.title, "title");
			const id = normOpt(input.id) ?? nextId("story");
			if (stories.some(s => s.id === id)) {
				throw { code: "VALIDATION_ERROR", message: `Story ${id} already exists`, retryable: false } satisfies IpcErrorV1;
			}
			const ts = nowMs();
			const story: StoryRecord = {
				id,
				title,
				parentId: null,
				forkSeq: null,
				forkRevision: null,
				personaId: normOpt(input.personaId),
				clock: {
					storyId: id,
					driver: input.clockDriver,
					storedClockAtMs: input.initialClockAtMs,
					effectiveClockAtMs: input.initialClockAtMs,
					anchorRealAtMs: input.clockDriver === "realtime" ? ts : null,
					paused: false,
					storyCapHours: input.clockCapHours ?? null,
					capExceeded: false,
				},
				cacheEpoch: "1",
				metaJson: normOpt(input.metaJson) ?? "{}",
				deletedAtMs: null,
				purged: false,
				createdAtMs: ts,
				updatedAtMs: ts,
			};
			stories.push(story);
			bumpRevision();
			return structuredClone({ ...story, clock: computeClock(story) });
		},

		storyListV1: async includeDeleted => {
			requireReady();
			return stories
				.filter(s => includeDeleted || s.deletedAtMs === null)
				.map(s => structuredClone({ ...s, clock: computeClock(s), visibilityEpoch: "1", restoreGeneration: "1" }));
		},

		storyAppendEventV1: async input => {
			requireReady();
			const storyId = requireText(input.storyId, "storyId");
			getStory(storyId);
			const channel = requireText(input.channel, "channel");
			const kind = requireText(input.kind, "kind");
			const seq = (tipSeqOf(storyId) + 1n).toString();
			const actorId = normOpt(input.actorId);
			const actorName = actorId ? people.find(p => p.id === actorId)?.name ?? null : null;
			const ts = nowMs();
			const ev: EventRecord = {
				storyId,
				ownerStoryId: storyId,
				seq,
				uid: normOpt(input.uid) ?? nextId("evt-uid"),
				originUid: null,
				atMs: normOpt(input.atMs) ?? ts,
				realAtMs: ts,
				channel,
				kind,
				actorId,
				actorName,
				place: normOpt(input.place),
				body: input.body,
				audienceIds: [...new Set(input.audienceIds.map(id => id.trim()).filter(Boolean))],
				metaJson: normOpt(input.metaJson) ?? "{}",
				deleted: false,
				purged: false,
				rev: "1",
			};
			events.push(ev);
			bumpRevision();
			return structuredClone(ev);
		},

		storyMutateEventV1: async input => {
			requireReady();
			const storyId = requireText(input.storyId, "storyId");
			const story = getStory(storyId);
			const targetSeq = parseNonNegativeBigInt(requireText(input.seq, "seq"), "seq")!;
			const current = resolveEvents(storyId).find(e => BigInt(e.seq) === targetSeq);
			if (!current) {
				throw { code: "EVENT_NOT_FOUND", message: `Event ${input.seq} not found on ${storyId}`, retryable: false } satisfies IpcErrorV1;
			}
			const newRev = bumpRevision();

			// Inductive CoW snapshot into direct non-purged children forked at or after targetSeq.
			for (const child of stories) {
				if (child.parentId !== storyId || child.purged || child.forkSeq === null) continue;
				if (BigInt(child.forkSeq) < targetSeq) continue;
				const hasOwn = events.some(e => e.ownerStoryId === child.id && BigInt(e.seq) === targetSeq);
				if (!hasOwn) {
					events.push({
						...structuredClone(current),
						storyId: child.id,
						ownerStoryId: child.id,
						uid: nextId("evt-cow"),
						originUid: current.originUid ?? current.uid,
					});
				}
			}

			recordInvalidations(storyId, current.seq, newRev);

			const existingOwn = events.find(e => e.ownerStoryId === storyId && BigInt(e.seq) === targetSeq);
			const shadow: EventRecord = existingOwn ?? {
				...structuredClone(current),
				storyId,
				ownerStoryId: storyId,
				uid: nextId("evt-shadow"),
				originUid: current.originUid ?? current.uid,
			};

			if (input.mutation.op === "editBody") {
				shadow.body = input.mutation.body;
			} else if (input.mutation.op === "softDelete") {
				shadow.deleted = true;
			} else if (input.mutation.op === "purge") {
				shadow.body = "";
				shadow.deleted = true;
				shadow.purged = true;
				shadow.audienceIds = [];
			}
			shadow.rev = nextBig(current.rev);
			if (!existingOwn) events.push(shadow);

			story.cacheEpoch = nextBig(story.cacheEpoch);
			story.updatedAtMs = nowMs();

			return structuredClone({ ...shadow, storyId });
		},

		storyForkV1: async input => {
			requireReady();
			const parentId = requireText(input.parentStoryId, "parentStoryId");
			const parent = getStory(parentId);
			const title = requireText(input.title, "title");
			const resolvedParent = resolveEvents(parentId);
			let maxParentSeq = parent.forkSeq !== null ? BigInt(parent.forkSeq) : 0n;
			for (const ev of resolvedParent) {
				const seq = BigInt(ev.seq);
				if (seq > maxParentSeq) maxParentSeq = seq;
			}
			const forkSeq = input.forkSeq == null ? maxParentSeq : parseNonNegativeBigInt(requireText(input.forkSeq, "forkSeq"), "forkSeq")!;
			if (forkSeq <= 0n || forkSeq > maxParentSeq) {
				throw structuredClone(phase1Fixtures.errors.forkSeqOutOfRange);
			}
			const newRev = bumpRevision();
			const id = nextId("story-fork");
			const ts = nowMs();
			const forked: StoryRecord = {
				id,
				title,
				parentId,
				forkSeq: forkSeq.toString(),
				forkRevision: newRev,
				personaId: parent.personaId,
				clock: {
					...structuredClone(parent.clock),
					storyId: id,
				},
				cacheEpoch: "1",
				metaJson: "{}",
				deletedAtMs: null,
				purged: false,
				createdAtMs: ts,
				updatedAtMs: ts,
			};
			stories.push(forked);
			return structuredClone({ ...forked, clock: computeClock(forked) });
		},

		storyTimelineV1: async (storyId, channel, viewerIds, limit) => {
			requireReady();
			const normalizedStoryId = requireText(storyId, "storyId");
			const story = getStory(normalizedStoryId);
			const channelFilter = normOpt(channel);
			const viewers = viewerIds?.map(v => v.trim()).filter(Boolean) ?? [];
			const filtered = resolveEvents(normalizedStoryId)
				.filter(e => !e.deleted && !e.purged)
				.filter(e => !channelFilter || e.channel === channelFilter)
				.filter(e => viewers.length === 0 || viewers.every(v => e.audienceIds.includes(v)))
				.slice(0, Math.max(0, limit));
			return {
				story: structuredClone({ ...story, clock: computeClock(story) }),
				databaseId,
				revision: revision.toString(),
				events: structuredClone(filtered),
			};
		},

		storyTimelinePageV1: async input => {
			requireReady();
			const story = getStory(input.storyId);
			const viewers = input.viewerIds ?? [];
			const seen = resolveEvents(input.storyId).filter(
				e =>
					!e.deleted && !e.purged && (!input.channel || e.channel === input.channel) && viewers.every(v => e.audienceIds.includes(v)) &&
					(!input.beforeSeq || BigInt(e.seq) < BigInt(input.beforeSeq)) && (!input.afterSeq || BigInt(e.seq) > BigInt(input.afterSeq)),
			);
			const limit = input.limit ?? 50;
			const page = input.afterSeq ? seen.slice(0, limit) : seen.slice(-limit);
			return structuredClone({
				story: { ...story, clock: computeClock(story) },
				databaseId,
				revision: revision.toString(),
				events: page,
				hasMore: seen.length > limit,
				nextBeforeSeq: page[0]?.seq ?? null,
				nextAfterSeq: page.at(-1)?.seq ?? null,
			});
		},
		storyLengthsV1: async storyIds => {
			requireReady();
			return storyIds.map(storyId => {
				const { personaId, forkSeq } = getStory(storyId);
				const seen = resolveEvents(storyId).filter(e => !e.deleted && !e.purged && !["variables", "caught_up", "chapter", "illustration"].includes(e.kind) && (e.channel === "scene" || !personaId || e.audienceIds.includes(personaId)));
				return { storyId, entries: seen.length, forkedAt: forkSeq === null ? null : seen.filter(e => BigInt(e.seq) <= BigInt(forkSeq)).length };
			});
		},

		storyPreviewsV1: async storyIds => {
			requireReady();
			return storyIds.map(storyId => {
				const { personaId } = getStory(storyId);
				const seen = resolveEvents(storyId).filter(e => !e.deleted && !e.purged && e.channel === "scene" && (!personaId || e.audienceIds.includes(personaId)));
				return { storyId, text: seen.at(-1)?.body ?? "" };
			});
		},

		storySearchV1: async (storyId, query, viewerIds, limit) => {
			requireReady();
			const normalizedStoryId = requireText(storyId, "storyId");
			const needle = query.trim().toLowerCase();
			if (!needle) return [];
			const viewers = viewerIds?.map(v => v.trim()).filter(Boolean) ?? [];
			return structuredClone(
				resolveEvents(normalizedStoryId)
					.filter(e => !e.deleted && !e.purged)
					.filter(e => viewers.length === 0 || viewers.every(v => e.audienceIds.includes(v)))
					.filter(e => e.body.toLowerCase().includes(needle))
					.slice(0, Math.max(0, limit)),
			);
		},

		storySetClockV1: async input => {
			requireReady();
			const story = getStory(requireText(input.storyId, "storyId"));
			const ts = nowMs();
			if (input.driver) {
				story.clock.driver = input.driver;
				if (input.driver === "realtime") {
					story.clock.anchorRealAtMs = ts;
				} else {
					story.clock.anchorRealAtMs = null;
				}
			}
			const clockAt = normOpt(input.clockAtMs);
			if (clockAt !== null) {
				parseNonNegativeBigInt(clockAt, "clockAtMs");
				story.clock.storedClockAtMs = clockAt;
				if (story.clock.driver === "realtime") story.clock.anchorRealAtMs = ts;
			}
			if (input.paused !== null && input.paused !== undefined) {
				story.clock.paused = input.paused;
				if (!input.paused && story.clock.driver === "realtime") {
					story.clock.anchorRealAtMs = ts;
				}
			}
			if (input.clearStoryCap) {
				story.clock.storyCapHours = null;
			} else if (input.storyCapHours !== null && input.storyCapHours !== undefined) {
				story.clock.storyCapHours = Math.max(0, Math.floor(input.storyCapHours));
			}
			story.updatedAtMs = ts;
			bumpRevision();
			return structuredClone(computeClock(story));
		},

		storySoftDeleteV1: async (targetKind, targetIds) => {
			requireReady();
			const ids = targetIds.map(id => requireText(id, "targetIds"));
			const targets = ids.map(id => {
				if (targetKind === "story") return getStory(id);
				const person = people.find(p => p.id === id);
				if (!person) throw { code: "PERSON_NOT_FOUND", message: `Person ${id} not found`, retryable: false } satisfies IpcErrorV1;
				return person;
			});
			const ts = nowMs();
			for (const target of targets) {
				target.deletedAtMs = ts;
				target.updatedAtMs = ts;
			}
			bumpRevision();
			return { targetKind, targetIds: ids, deletedAtMs: ts, permanent: false };
		},

		memoryUpsertShortTermV1: async input => {
			requireReady();
			const storyId = requireText(input.storyId, "storyId");
			getStory(storyId);
			const noteKey = requireText(input.noteKey, "noteKey");
			const body = requireText(input.body, "body");
			const originSeq = normOpt(input.originSeq) ?? tipSeqOf(storyId).toString();
			let witnessIds = input.witnessIds?.map(s => s.trim()).filter(Boolean) ?? [];
			if (BigInt(originSeq) > 0n) {
				const ev = findEffectiveEvent(storyId, originSeq);
				if (!ev) throw { code: "EVENT_NOT_FOUND", message: `Origin event ${originSeq} not found`, retryable: false } satisfies IpcErrorV1;
				witnessIds = intersectWitnesses(ev.audienceIds, input.witnessIds);
			}
			const newRev = bumpRevision();
			const note: ShortTermNote = {
				id: nextId("stn"),
				storyId,
				kind: input.kind,
				noteKey,
				body,
				status: "active",
				pinned: input.pinned ?? false,
				userOverride: false,
				suppressed: false,
				originSeq,
				createdRev: newRev,
				witnessIds,
			};
			shortTermNotes.push(note);
			return structuredClone(note);
		},

		memoryUpsertWorldFactV1: async input => {
			requireReady();
			const storyId = requireText(input.storyId, "storyId");
			getStory(storyId);
			const factKey = requireText(input.factKey, "factKey");
			const title = requireText(input.title, "title");
			const originSeq = normOpt(input.originSeq) ?? tipSeqOf(storyId).toString();
			let witnessIds = input.witnessIds?.map(s => s.trim()).filter(Boolean) ?? [];
			if (BigInt(originSeq) > 0n) {
				const ev = findEffectiveEvent(storyId, originSeq);
				if (!ev) throw { code: "EVENT_NOT_FOUND", message: `Origin event ${originSeq} not found`, retryable: false } satisfies IpcErrorV1;
				witnessIds = intersectWitnesses(ev.audienceIds, input.witnessIds);
			}
			const newRev = bumpRevision();
			const fact: WorldFact = {
				id: nextId("wf"),
				storyId,
				kind: input.kind,
				factKey,
				title,
				status: input.status ?? "ongoing",
				detail: input.detail,
				originSeq,
				createdRev: newRev,
				storyDate: normOpt(input.storyDate) ?? "",
				volatile: input.volatile ?? false,
				pinned: false,
				userOverride: false,
				suppressed: false,
				witnessIds,
			};
			worldFacts.push(fact);
			return structuredClone(fact);
		},

		memoryUpsertBeliefV1: async input => {
			requireReady();
			const storyId = requireText(input.storyId, "storyId");
			getStory(storyId);
			const ownerId = requireText(input.ownerId, "ownerId");
			const topicKey = requireText(input.topicKey, "topicKey");
			const value = requireText(input.value, "value");
			const originSeq = normOpt(input.originSeq) ?? tipSeqOf(storyId).toString();
			if (BigInt(originSeq) > 0n) {
				const ev = findEffectiveEvent(storyId, originSeq);
				if (!ev) throw { code: "EVENT_NOT_FOUND", message: `Origin event ${originSeq} not found`, retryable: false } satisfies IpcErrorV1;
				if (!ev.audienceIds.includes(ownerId)) {
					throw { code: "VALIDATION_ERROR", message: `Belief owner ${ownerId} is not in origin event audience`, retryable: false } satisfies IpcErrorV1;
				}
			}
			const newRev = bumpRevision();
			const belief: CharacterBelief = {
				id: nextId("cb"),
				storyId,
				ownerId,
				topicKey,
				value,
				detail: input.detail,
				sourceKind: input.sourceKind,
				originFactId: normOpt(input.originFactId),
				originSeq,
				createdRev: newRev,
				isPrivate: input.isPrivate,
				status: "active",
				pinned: false,
				userOverride: false,
				suppressed: false,
			};
			beliefs.push(belief);
			return structuredClone(belief);
		},

		memoryListV1: async query => {
			requireReady();
			const storyId = requireText(query.storyId, "storyId");
			const line = lineageOf(storyId);
			const viewers = query.viewerIds?.map(v => v.trim()).filter(Boolean) ?? [];

			const winningNotes = resolveWinningVersions(shortTermNotes, line, "short_term_note", r => `${r.kind}:${r.noteKey}`);
			const winningFacts = resolveWinningVersions(worldFacts, line, "world_fact", r => `${r.kind}:${r.factKey}`);
			const winningBeliefs = resolveWinningVersions(beliefs, line, "character_belief", r => `${r.ownerId}:${r.topicKey}`);
			const winningMemories = resolveWinningVersions(characterMemories, line, "character_memory", r => `${r.ownerId}:${r.topicKey}`);

			const activeFilter = <T extends { suppressed: boolean; status: string }>(row: T) =>
				query.includeInactive || (!row.suppressed && row.status !== "stale" && row.status !== "expired");

			const filteredNotes = winningNotes
				.filter(activeFilter)
				.filter(n => viewers.length === 0 || viewers.every(v => n.witnessIds.includes(v)));

			const filteredFacts = winningFacts
				.filter(activeFilter)
				.filter(f => viewers.length === 0 || viewers.every(v => f.witnessIds.includes(v)));

			let outBeliefs: CharacterBelief[] = [];
			let sharedBeliefs: SharedBeliefProjection[] = [];
			let outMemories: CharacterMemory[] = [];

			if (query.groupSecretFilter) {
				// Zero-leak S1 guarantee: beliefs MUST be empty in group secret filter mode.
				outBeliefs = [];
				outMemories = winningMemories
					.filter(activeFilter)
					.filter(m => !m.isPrivate && BigInt(m.originSeq) > 0n)
					.filter(m => {
						const ev = findEffectiveEvent(storyId, m.originSeq);
						return !!ev && viewers.every(v => ev.audienceIds.includes(v));
					});
				if (viewers.length >= 2) {
					const byTopic = new Map<string, CharacterBelief[]>();
					for (const b of winningBeliefs) {
						if (b.suppressed || b.status !== "active" || b.isPrivate) continue;
						if (!viewers.includes(b.ownerId)) continue;
						const list = byTopic.get(b.topicKey) ?? [];
						list.push(b);
						byTopic.set(b.topicKey, list);
					}
					for (const [topicKey, list] of byTopic.entries()) {
						const byOwner = new Map(list.map(b => [b.ownerId, b]));
						if (!viewers.every(v => byOwner.has(v))) continue;
						const values = viewers.map(v => byOwner.get(v)!.value);
						const normalized = new Set(values.map(v => v.trim().toLowerCase()));
						if (normalized.size === 1) {
							// Physically omit detail, sourceKind, originFactId, originSeq.
							sharedBeliefs.push({
								topicKey,
								value: values[0],
								speakerIds: [...viewers],
							});
						}
					}
				}
			} else {
				outBeliefs = winningBeliefs
					.filter(activeFilter)
					.filter(b => viewers.length === 0 || viewers.includes(b.ownerId));
				outMemories = winningMemories
					.filter(activeFilter)
					.filter(m => viewers.length === 0 || viewers.includes(m.ownerId));
				sharedBeliefs = [];
			}

			return {
				storyId,
				revision: revision.toString(),
				shortTermNotes: structuredClone(filteredNotes),
				worldFacts: structuredClone(filteredFacts),
				beliefs: structuredClone(outBeliefs),
				sharedBeliefs: structuredClone(sharedBeliefs),
				characterMemories: structuredClone(outMemories),
			};
		},

		memoryMutateItemV1: async input => {
			requireReady();
			const storyId = requireText(input.storyId, "storyId");
			getStory(storyId);
			const itemId = requireText(input.itemId, "itemId");
			const line = lineageOf(storyId);
			const newRev = bumpRevision();

			const applyFlags = <T extends { pinned: boolean; suppressed: boolean; userOverride: boolean; status: string }>(
				next: T,
				activeStatus: T["status"],
			) => {
				if (input.action.action === "pin") next.pinned = true;
				else if (input.action.action === "unpin") next.pinned = false;
				else if (input.action.action === "suppress") next.suppressed = true;
				else if (input.action.action === "unsuppress") next.suppressed = false;
				else if (input.action.action === "edit") {
					next.userOverride = true;
					next.status = activeStatus;
				}
			};

			if (input.kind === "short_term_note") {
				const prior = resolveWinningVersions(shortTermNotes, line, "short_term_note", r => `${r.kind}:${r.noteKey}`)
					.find(r => r.id === itemId);
				if (!prior) throw { code: "MEMORY_NOT_FOUND", message: `Short-term note ${itemId} not found`, retryable: false } satisfies IpcErrorV1;
				const next: ShortTermNote = { ...structuredClone(prior), id: nextId("stn"), storyId, createdRev: newRev };
				applyFlags(next, "active");
				if (input.action.action === "edit") next.body = input.action.text;
				shortTermNotes.push(next);
				return {
					storyId, kind: input.kind, newItemId: next.id, createdRev: newRev,
					effectiveStatus: next.status, pinned: next.pinned, suppressed: next.suppressed, userOverride: next.userOverride,
				};
			}

			if (input.kind === "world_fact") {
				const prior = resolveWinningVersions(worldFacts, line, "world_fact", r => `${r.kind}:${r.factKey}`)
					.find(r => r.id === itemId);
				if (!prior) throw { code: "MEMORY_NOT_FOUND", message: `World fact ${itemId} not found`, retryable: false } satisfies IpcErrorV1;
				const next: WorldFact = { ...structuredClone(prior), id: nextId("wf"), storyId, createdRev: newRev };
				applyFlags(next, "ongoing");
				if (input.action.action === "edit") next.title = input.action.text;
				worldFacts.push(next);
				return {
					storyId, kind: input.kind, newItemId: next.id, createdRev: newRev,
					effectiveStatus: next.status, pinned: next.pinned, suppressed: next.suppressed, userOverride: next.userOverride,
				};
			}

			if (input.kind === "character_belief") {
				const prior = resolveWinningVersions(beliefs, line, "character_belief", r => `${r.ownerId}:${r.topicKey}`)
					.find(r => r.id === itemId);
				if (!prior) throw { code: "MEMORY_NOT_FOUND", message: `Belief ${itemId} not found`, retryable: false } satisfies IpcErrorV1;
				const next: CharacterBelief = { ...structuredClone(prior), id: nextId("cb"), storyId, createdRev: newRev };
				applyFlags(next, "active");
				if (input.action.action === "edit") next.value = input.action.text;
				beliefs.push(next);
				return {
					storyId, kind: input.kind, newItemId: next.id, createdRev: newRev,
					effectiveStatus: next.status, pinned: next.pinned, suppressed: next.suppressed, userOverride: next.userOverride,
				};
			}

			throw { code: "VALIDATION_ERROR", message: `Unsupported memory kind ${input.kind} in mock`, retryable: false } satisfies IpcErrorV1;
		},

		providerUpsertProfileV1: async input => {
			requireReady();
			const name = requireText(input.name, "name");
			const defaultModel = requireText(input.defaultModel, "defaultModel");
			if (input.maxContextTokens <= 0 || input.maxOutputTokens <= 0 || input.maxOutputTokens >= input.maxContextTokens) {
				throw { code: "VALIDATION_ERROR", message: "maxOutputTokens must be > 0 and < maxContextTokens", retryable: false } satisfies IpcErrorV1;
			}
			const id = normOpt(input.id) ?? nextId("prof");
			const baseUrl = (input.baseUrl ?? "").trim(); // Empty string is the canonical default.
			const ts = nowMs();
			const existing = profiles.find(p => p.id === id);
			if (existing) {
				if ((existing.providerKind !== input.providerKind || existing.baseUrl !== baseUrl) && existing.apiKeys.length > 0) {
					throw { code: "VALIDATION_ERROR", message: "Cannot change provider or base URL while keys exist", retryable: false } satisfies IpcErrorV1;
				}
				existing.name = name;
				existing.providerKind = input.providerKind;
				existing.baseUrl = baseUrl;
				existing.defaultModel = defaultModel;
				existing.maxContextTokens = input.maxContextTokens;
				existing.maxOutputTokens = input.maxOutputTokens;
				existing.enabled = input.enabled;
				existing.updatedAtMs = ts;
				return profileView(existing);
			}
			const profile: ProviderProfile = {
				id,
				name,
				providerKind: input.providerKind,
				baseUrl,
				defaultModel,
				hasSecret: secrets.has(id),
				maxContextTokens: input.maxContextTokens,
				maxOutputTokens: input.maxOutputTokens,
				enabled: input.enabled,
				createdAtMs: ts,
				updatedAtMs: ts,
				apiKeys: [],
				activeKeyId: null,
			};
			profiles.push(profile);
			return profileView(profile);
		},

		providerListProfilesV1: async () => {
			requireReady();
			return profiles.map(profileView);
		},

		providerSetSecretV1: async (profileId, secret) => {
			requireReady();
			const id = requireText(profileId, "profileId");
			const profile = profiles.find(p => p.id === id);
			if (!profile) {
				throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: `Provider profile ${id} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const cleaned = normOpt(secret);
			const ts = nowMs();
			if (cleaned !== null) {
				if (profile.baseUrl.startsWith("http://")) {
					throw { code: "VALIDATION_ERROR", message: "Cannot store key on http:// profile", retryable: false } satisfies IpcErrorV1;
				}
				let pool = keySecrets.get(id);
				if (!pool) {
					pool = new Map();
					keySecrets.set(id, pool);
				}
				const active = profile.apiKeys.find(k => k.isActive);
				if (active) {
					active.updatedAtMs = ts;
					pool.set(active.id, cleaned);
				} else {
					const keyId = nextId("key");
					const sortOrder = profile.apiKeys.reduce((m, k) => Math.max(m, k.sortOrder + 1), 0);
					profile.apiKeys.push({
						id: keyId,
						profileId: id,
						label: "",
						isActive: true,
						sortOrder,
						createdAtMs: ts,
						updatedAtMs: ts,
					});
					pool.set(keyId, cleaned);
				}
			} else {
				profile.apiKeys = [];
				keySecrets.delete(id);
			}
			profile.updatedAtMs = ts;
			syncProfileKeys(profile);
			// Never echo secret value back.
			return { profileId: id, hasSecret: secrets.has(id) };
		},

		providerAddApiKeyV1: async (profileId, label, secret, activate) => {
			requireReady();
			const id = requireText(profileId, "profileId");
			const raw = requireText(secret, "secret");
			const profile = profiles.find(p => p.id === id);
			if (!profile) {
				throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: `Provider profile ${id} not found`, retryable: false } satisfies IpcErrorV1;
			}
			if (profile.baseUrl.startsWith("http://")) {
				throw { code: "VALIDATION_ERROR", message: "Cannot store key on http:// profile", retryable: false } satisfies IpcErrorV1;
			}
			let pool = keySecrets.get(id);
			if (!pool) {
				pool = new Map();
				keySecrets.set(id, pool);
			}
			const makeActive = activate || profile.apiKeys.length === 0 || !profile.apiKeys.some(k => k.isActive);
			if (makeActive) {
				for (const k of profile.apiKeys) k.isActive = false;
			}
			const ts = nowMs();
			const keyId = nextId("key");
			const sortOrder = profile.apiKeys.reduce((m, k) => Math.max(m, k.sortOrder + 1), 0);
			profile.apiKeys.push({
				id: keyId,
				profileId: id,
				label: (label ?? "").trim(),
				isActive: makeActive,
				sortOrder,
				createdAtMs: ts,
				updatedAtMs: ts,
			});
			pool.set(keyId, raw);
			profile.updatedAtMs = ts;
			return profileView(profile);
		},

		providerRenameApiKeyV1: async (profileId, keyId, label) => {
			requireReady();
			const id = requireText(profileId, "profileId");
			const kid = requireText(keyId, "keyId");
			const profile = profiles.find(p => p.id === id);
			if (!profile) {
				throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: `Provider profile ${id} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const found = profile.apiKeys.find(k => k.id === kid);
			if (!found) {
				throw { code: "VALIDATION_ERROR", message: `API key ${kid} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const ts = nowMs();
			found.label = (label ?? "").trim();
			found.updatedAtMs = ts;
			profile.updatedAtMs = ts;
			return profileView(profile);
		},

		providerDeleteApiKeyV1: async (profileId, keyId) => {
			requireReady();
			const id = requireText(profileId, "profileId");
			const kid = requireText(keyId, "keyId");
			const profile = profiles.find(p => p.id === id);
			if (!profile) {
				throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: `Provider profile ${id} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const at = profile.apiKeys.findIndex(k => k.id === kid);
			if (at < 0) {
				throw { code: "VALIDATION_ERROR", message: `API key ${kid} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const [removed] = profile.apiKeys.splice(at, 1);
			keySecrets.get(id)?.delete(kid);
			const ts = nowMs();
			if (removed.isActive && profile.apiKeys.length > 0) {
				profile.apiKeys.sort((a, b) => a.sortOrder - b.sortOrder || Number(BigInt(a.createdAtMs) - BigInt(b.createdAtMs)) || a.id.localeCompare(b.id));
				profile.apiKeys[0].isActive = true;
				profile.apiKeys[0].updatedAtMs = ts;
			}
			profile.updatedAtMs = ts;
			return profileView(profile);
		},

		providerSelectApiKeyV1: async (profileId, keyId) => {
			requireReady();
			const id = requireText(profileId, "profileId");
			const kid = requireText(keyId, "keyId");
			const profile = profiles.find(p => p.id === id);
			if (!profile) {
				throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: `Provider profile ${id} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const found = profile.apiKeys.find(k => k.id === kid);
			if (!found) {
				throw { code: "VALIDATION_ERROR", message: `API key ${kid} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const ts = nowMs();
			for (const k of profile.apiKeys) k.isActive = k.id === kid;
			found.updatedAtMs = ts;
			profile.updatedAtMs = ts;
			return profileView(profile);
		},

		providerGetBudgetV1: async () => {
			requireReady();
			return structuredClone(budget);
		},

		providerSetBudgetPolicyV1: async input => {
			requireReady();
			const daily = normOpt(input.dailyLimitMicrousd);
			const monthly = normOpt(input.monthlyLimitMicrousd);
			parseNonNegativeBigInt(daily, "dailyLimitMicrousd");
			parseNonNegativeBigInt(monthly, "monthlyLimitMicrousd");
			const nextPolicy: BudgetPolicy = {
				dailyLimitMicrousd: daily,
				monthlyLimitMicrousd: monthly,
				updatedAtMs: nowMs(),
			};
			budget.policy = nextPolicy;
			return structuredClone(nextPolicy);
		},

		providerPlanContextV1: async input => {
			requireReady();
			return planFourBuckets(input);
		},
	};

	return {
		handlers,
		trashPerson(id, restore) {
			const p = people.find(p => p.id === id && p.deletedAtMs && p.name !== "[Purged]");
			if (!p) return;
			if (restore) p.deletedAtMs = null;
			else Object.assign(p, { name: "[Purged]", cardJson: "{}", metaJson: "{}" });
			bumpRevision();
		},
		imageReferences: includeDeleted => JSON.stringify([
			people.filter(p => includeDeleted || !p.deletedAtMs),
			stories.filter(s => !s.purged && (includeDeleted || !s.deletedAtMs)),
			events.filter(e => !e.purged && (includeDeleted || !e.deleted)),
		]),
		getPerson: personId => {
			const found = people.find(p => p.id === personId);
			return found ? structuredClone(found) : undefined;
		},
		addInternalPerson: createInternalPerson,
		getStory: storyId => {
			const found = stories.find(s => s.id === storyId);
			return found ? structuredClone({ ...found, clock: computeClock(found) }) : undefined;
		},
		addInternalStory: createInternalStory,
		bumpStoryCacheEpoch,
		getEffectiveEvent: (storyId, seqStr) => {
			try {
				const found = findEffectiveEvent(storyId, seqStr);
				return found ? structuredClone(found) : null;
			} catch {
				return null;
			}
		},
		updateInternalEventSwipe,
		getTimelineSnapshot,
		getProfile: profileId => {
			const found = profiles.find(p => p.id === profileId);
			return found ? profileView(found) : undefined;
		},
		removeProfile: profileId => {
			const at = profiles.findIndex(p => p.id === profileId);
			if (at >= 0) profiles.splice(at, 1);
			secrets.delete(profileId);
			keySecrets.delete(profileId);
		},
		hasSecret: profileId => secrets.has(profileId),
		tipSeqOf: storyId => tipSeqOf(storyId),
		setEventMeta: (storyId, seq, metaJson) => {
			const event = events.find(e => e.storyId === storyId && e.seq === seq);
			if (!event) return;
			Object.assign(event, { metaJson, rev: (BigInt(event.rev) + 1n).toString() });
			bumpRevision();
		},
		appendInternalEvent,
	};
}

export function createPhase1MockHandlers(requireReady: () => void): Phase1Commands {
	return createPhase1MockState(requireReady).handlers;
}
