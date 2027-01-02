import type {
	CharacterRoutineV1 as CharacterRoutine,
	EraSkinV1 as EraSkin,
	EvaluateProactiveInputV1_Deserialize as EvaluateProactiveInput,
	EventRecordV1_Serialize as EventRecord,
	IpcErrorV1,
	ProactiveDeliverOutcomePayloadV1_Serialize as ProactiveDeliverOutcomePayload,
	ProactiveEvalResultV1_Serialize as ProactiveEvalResult,
	ProactivePolicyV1_Serialize as ProactivePolicy,
	ReadAnnotationKindV1 as ReadAnnotationKind,
	ReadAnnotationV1_Serialize as ReadAnnotation,
	ReadProgressV1 as ReadProgress,
	ReadViewChapterV1_Serialize as ReadViewChapter,
	ReadViewItemV1_Serialize as ReadViewItem,
	ReadViewSnapshotV1_Serialize as ReadViewSnapshot,
	RoutineStatusV1 as RoutineStatus,
	SceneHandoffInputV1_Deserialize as SceneHandoffInput,
	SceneHandoffResultV1_Serialize as SceneHandoffResult,
	ScheduledEventKindV1 as ScheduledEventKind,
	ScheduledEventStatusV1 as ScheduledEventStatus,
	ScheduledEventV1_Serialize as ScheduledEvent,
	SetProactivePolicyInputV1 as SetProactivePolicyInput,
	SetReadProgressInputV1 as SetReadProgressInput,
	SetStoryEraInputV1_Deserialize as SetStoryEraInput,
	StoryEraSettingsV1 as StoryEraSettings,
	StoryThreadV1 as StoryThread,
	SurfaceKindV1 as SurfaceKind,
	TaskRecordV1_Serialize as Task,
	TaskSubmitResultV1_Serialize as TaskSubmitResult,
	UpsertReadAnnotationInputV1_Deserialize as UpsertReadAnnotationInput,
	UpsertRoutineInputV1_Deserialize as UpsertRoutineInput,
	UpsertThreadInputV1_Deserialize as UpsertThreadInput,
	commands,
} from "$/lib/bindings";
import phase5Golden from "../../../plans/contracts/phase5-v1.fixtures.json?raw";
import type { Phase1MockContext } from "./phase1Mock";
import type { Phase2TaskBridge } from "./phase2Mock";

export interface Phase5Fixtures {
	setEraInput: SetStoryEraInput;
	eraSettings: StoryEraSettings;
	upsertThreadInput: UpsertThreadInput;
	threads: StoryThread[];
	handoffInput: SceneHandoffInput;
	handoffResult: SceneHandoffResult;
	readViewQuery: { storyId: string; viewerId: string };
	readView: ReadViewSnapshot;
	upsertAnnotationInput: UpsertReadAnnotationInput;
	annotation: ReadAnnotation;
	setProgressInput: SetReadProgressInput;
	progress: ReadProgress;
	upsertRoutineInput: UpsertRoutineInput;
	routine: CharacterRoutine;
	setPolicyInput: SetProactivePolicyInput;
	policy: ProactivePolicy;
	scheduledEvent: ScheduledEvent;
	evaluateInput: EvaluateProactiveInput;
	evaluateResult: ProactiveEvalResult;
	deliverOutcome: ProactiveDeliverOutcomePayload;
	errors: {
		threadNotFound: IpcErrorV1;
		scheduledEventNotFound: IpcErrorV1;
	};
}

export const phase5Fixtures: Phase5Fixtures = JSON.parse(phase5Golden);

type Phase5Commands = Pick<
	typeof commands,
	| "surfaceSetEraV1"
	| "surfaceUpsertThreadV1"
	| "surfaceListThreadsV1"
	| "surfaceHandoffToSceneV1"
	| "readViewGetV1"
	| "readAnnotationsListV1"
	| "readAnnotationUpsertV1"
	| "readAnnotationDeleteV1"
	| "readProgressSetV1"
	| "scheduleUpsertRoutineV1"
	| "scheduleGetProactivePolicyV1"
	| "scheduleSetProactivePolicyV1"
	| "scheduleEvaluateAndEnqueueV1"
	| "scheduleListEventsV1"
	| "scheduleCancelEventV1"
>;

const ERA_SKINS = new Set<EraSkin>(["modern", "historical_letter", "fantasy_scroll", "scifi_comm"]);
const SURFACE_KINDS = new Set<SurfaceKind>(["dm", "group", "call", "board", "letter", "notice"]);
const ROUTINE_STATUSES = new Set<RoutineStatus>(["free", "busy", "sleep"]);
const ANNOTATION_KINDS = new Set<ReadAnnotationKind>(["highlight", "bookmark", "note"]);
const FOUR_HOURS_MS = 14_400_000n;
const DAY_MS = 86_400_000n;

const nowMs = () => Date.now().toString();
const nextBig = (value: string) => (BigInt(value) + 1n).toString();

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

function validationError(message: string): never {
	throw { code: "VALIDATION_ERROR", message, retryable: false } satisfies IpcErrorV1;
}

function dedupeSorted(ids: string[] | null | undefined): string[] {
	return [...new Set((ids ?? []).map(s => s.trim()).filter(Boolean))].sort();
}

function parseNonNegativeBigInt(raw: string, field: string): bigint {
	const trimmed = raw.trim();
	if (!/^\d+$/.test(trimmed)) {
		validationError(`${field} must be a non-negative integer string`);
	}
	return BigInt(trimmed);
}

// Pure synchronous SHA-256 (UTF-8 bytes -> lowercase hex) so canonical_pair_channel
// matches Rust's sha256_hex(serde_json::to_vec(&pair))[..24] identically in browser & jsdom.
const SHA256_K = [
	0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
	0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
	0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
	0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
	0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
	0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
	0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
	0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

function rotr(x: number, n: number): number {
	return (x >>> n) | (x << (32 - n));
}

function sha256Hex(input: string): string {
	const bytes = new TextEncoder().encode(input);
	const bitLen = bytes.length * 8;
	const paddedLen = Math.ceil((bytes.length + 9) / 64) * 64;
	const padded = new Uint8Array(paddedLen);
	padded.set(bytes);
	padded[bytes.length] = 0x80;
	const view = new DataView(padded.buffer);
	view.setUint32(paddedLen - 8, Math.floor(bitLen / 0x1_0000_0000), false);
	view.setUint32(paddedLen - 4, bitLen >>> 0, false);

	let h0 = 0x6a09e667;
	let h1 = 0xbb67ae85;
	let h2 = 0x3c6ef372;
	let h3 = 0xa54ff53a;
	let h4 = 0x510e527f;
	let h5 = 0x9b05688c;
	let h6 = 0x1f83d9ab;
	let h7 = 0x5be0cd19;

	const w = new Uint32Array(64);
	for (let offset = 0; offset < paddedLen; offset += 64) {
		for (let i = 0; i < 16; i++) w[i] = view.getUint32(offset + i * 4, false);
		for (let i = 16; i < 64; i++) {
			const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
			const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
			w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
		}
		let a = h0;
		let b = h1;
		let c = h2;
		let d = h3;
		let e = h4;
		let f = h5;
		let g = h6;
		let h = h7;
		for (let i = 0; i < 64; i++) {
			const S1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
			const ch = (e & f) ^ (~e & g);
			const temp1 = (h + S1 + ch + SHA256_K[i] + w[i]) >>> 0;
			const S0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
			const maj = (a & b) ^ (a & c) ^ (b & c);
			const temp2 = (S0 + maj) >>> 0;
			h = g;
			g = f;
			f = e;
			e = (d + temp1) >>> 0;
			d = c;
			c = b;
			b = a;
			a = (temp1 + temp2) >>> 0;
		}
		h0 = (h0 + a) >>> 0;
		h1 = (h1 + b) >>> 0;
		h2 = (h2 + c) >>> 0;
		h3 = (h3 + d) >>> 0;
		h4 = (h4 + e) >>> 0;
		h5 = (h5 + f) >>> 0;
		h6 = (h6 + g) >>> 0;
		h7 = (h7 + h) >>> 0;
	}
	return [h0, h1, h2, h3, h4, h5, h6, h7].map(n => n.toString(16).padStart(8, "0")).join("");
}

export function canonicalPairChannel(prefix: "dm" | "letter", p1: string, p2: string): string {
	const pair = [p1.trim(), p2.trim()].sort();
	return `${prefix}:p_${sha256Hex(JSON.stringify(pair)).slice(0, 24)}`;
}

const storyDateOf = (atMs: string) => new Date(Number(atMs)).toLocaleDateString("sv");

function renderStyleFor(channel: string, kind: string, eraSkin: EraSkin): string {
	if (kind === "transition") return "divider";
	if (channel === "scene") return "prose";
	if (channel.startsWith("dm:") || channel.startsWith("group:")) {
		switch (eraSkin) {
			case "historical_letter":
				return "letter";
			case "fantasy_scroll":
				return "scroll";
			case "scifi_comm":
				return "comm";
			default:
				return "bubble";
		}
	}
	if (channel.startsWith("letter:")) return "letter";
	if (channel.startsWith("call:")) return "call_log";
	if (channel.startsWith("board:") || channel.startsWith("notice:")) return "notice";
	return "prose";
}

function statusSeverity(status: RoutineStatus): number {
	if (status === "sleep") return 2;
	if (status === "busy") return 1;
	return 0;
}

interface InternalRoutine extends CharacterRoutine {
	precedenceKey: string;
}

interface InternalAnnotation extends ReadAnnotation {
	eventRev: string;
	deletedAtMs: string | null;
}

interface InternalScheduledEvent extends ScheduledEvent {
	requestId: string | null;
	claimedAtMs: string | null;
	dispatchedAtMs: string | null;
	deliveredAtMs: string | null;
	quotaDayUtc: string | null;
	lastWakeAtMs: string | null;
}

export function evaluateRoutineAt(
	routines: InternalRoutine[],
	storyClockAtMs: bigint,
	channel: string,
): RoutineStatus {
	const d = new Date(Number(storyClockAtMs));
	const weekday0Mon = (d.getDay() + 6) % 7;
	const bit = 1 << weekday0Mon;
	const minute = d.getHours() * 60 + d.getMinutes();

	const matches = routines.filter(
		r =>
			(r.weekdayMask & bit) !== 0 &&
			r.startMinute <= minute &&
			minute < r.endMinute &&
			(r.channelScope === "*" || r.channelScope === channel),
	);
	if (matches.length === 0) return "free";

	matches.sort((a, b) => {
		const sevDiff = statusSeverity(b.status) - statusSeverity(a.status);
		if (sevDiff !== 0) return sevDiff;
		const aSpec = a.channelScope === channel ? 1 : 0;
		const bSpec = b.channelScope === channel ? 1 : 0;
		if (bSpec !== aSpec) return bSpec - aSpec;
		const pkDiff = a.precedenceKey.localeCompare(b.precedenceKey);
		if (pkDiff !== 0) return pkDiff;
		return a.id.localeCompare(b.id);
	});
	return matches[0].status;
}

export function inQuietHours(realMs: bigint, quietStartMinute: number, quietEndMinute: number): boolean {
	if (quietStartMinute === quietEndMinute) return false;
	const d = new Date(Number(realMs));
	const minute = d.getHours() * 60 + d.getMinutes();
	if (quietStartMinute < quietEndMinute) {
		return minute >= quietStartMinute && minute < quietEndMinute;
	}
	return minute >= quietStartMinute || minute < quietEndMinute;
}

function isTerminalScheduledStatus(status: ScheduledEventStatus): boolean {
	return status === "delivered" || status === "cancelled" || status === "failed" || status === "skipped";
}

function readStateKey(storyId: string, threadId: string, viewerId: string): string {
	return `${storyId}::${threadId}::${viewerId}`;
}

function progressKey(storyId: string, viewerId: string): string {
	return `${storyId}::${viewerId}`;
}

function stripAnnotation(ann: InternalAnnotation): ReadAnnotation {
	const { eventRev: _rev, deletedAtMs: _del, ...rest } = ann;
	return structuredClone(rest);
}

function stripScheduledEvent(ev: InternalScheduledEvent): ScheduledEvent {
	const {
		requestId: _req,
		claimedAtMs: _cl,
		dispatchedAtMs: _disp,
		deliveredAtMs: _del,
		quotaDayUtc: _qd,
		lastWakeAtMs: _lw,
		...rest
	} = ev;
	return structuredClone(rest);
}

function defaultPolicy(storyId: string): ProactivePolicy {
	return {
		storyId,
		enabled: false,
		quietStartMinute: 1380,
		quietEndMinute: 420,
		minCooldownMs: "1800000",
		busyDebounceMs: "300000",
		maxDailyProactive: 5,
		chattinessMilli: 500,
		failing: false,
		updatedAtMs: nowMs(),
	};
}

export function createPhase5MockHandlers(
	requireStoryReady: () => void,
	phase1: Phase1MockContext,
	bridge: Phase2TaskBridge,
): Phase5Commands {
	const eraSettings = new Map<string, StoryEraSettings>([
		[phase5Fixtures.eraSettings.storyId, structuredClone(phase5Fixtures.eraSettings)],
	]);

	// Track per-story authorized cast dynamically from persona, seeded events, and upserted threads.
	const extraCast = new Map<string, Set<string>>();

	// Seed initial DM thread on `dm:person-yuna` so Phase 1's event #2 gives viewer-scoped
	// unreadCount=1 for person-me and 0 visibility for person-minji without mutating Phase 1 timeline.
	const threads: Array<Omit<StoryThread, "unreadCount" | "lastReadSeq" | "lastMessage"> & { deletedAtMs: string | null }> = [
		{
			id: phase5Fixtures.threads[0].id,
			storyId: phase5Fixtures.threads[0].storyId,
			channel: "dm:person-yuna",
			surfaceKind: "dm",
			title: phase5Fixtures.threads[0].title,
			participantIds: [...phase5Fixtures.threads[0].participantIds],
			muted: phase5Fixtures.threads[0].muted,
			createdAtMs: phase5Fixtures.threads[0].createdAtMs,
			updatedAtMs: phase5Fixtures.threads[0].updatedAtMs,
			deletedAtMs: null,
		},
	];

	const threadReadStates = new Map<string, string>();
	const annotations: InternalAnnotation[] = [];
	const readProgress = new Map<string, ReadProgress>();

	const routines: InternalRoutine[] = [
		{
			...structuredClone(phase5Fixtures.routine),
			precedenceKey: "0001-rout-001",
		},
	];

	const policies = new Map<string, ProactivePolicy>([
		[phase5Fixtures.policy.storyId, structuredClone(phase5Fixtures.policy)],
	]);

	const scheduledEvents: InternalScheduledEvent[] = [
		{
			...structuredClone(phase5Fixtures.scheduledEvent),
			requestId: null,
			claimedAtMs: null,
			dispatchedAtMs: null,
			deliveredAtMs: null,
			quotaDayUtc: null,
			lastWakeAtMs: null,
		},
	];

	let threadSerial = 1;
	let annSerial = 1;
	let routineSerial = 1;
	let schedSerial = 1;

	function checkStoryExists(storyId: string) {
		const story = phase1.getStory(storyId);
		if (!story) {
			throw { code: "STORY_NOT_FOUND", message: `Story ${storyId} not found`, retryable: false } satisfies IpcErrorV1;
		}
		return story;
	}

	function checkActivePerson(personId: string, field: string) {
		const person = phase1.getPerson(personId);
		if (!person || person.deletedAtMs !== null) {
			validationError(`${field} references unknown or deleted person "${personId}"`);
		}
		return person;
	}

	function getStoryCast(storyId: string): Set<string> {
		const cast = new Set<string>(extraCast.get(storyId) ?? []);
		const story = phase1.getStory(storyId);
		if (story?.personaId) cast.add(story.personaId);
		for (const ev of phase1.getTimelineSnapshot(storyId).events) {
			if (ev.actorId) cast.add(ev.actorId);
			for (const id of ev.audienceIds) cast.add(id);
		}
		for (const t of threads) {
			if (t.storyId === storyId && t.deletedAtMs === null) {
				for (const id of t.participantIds) cast.add(id);
			}
		}
		return cast;
	}

	function addStoryCast(storyId: string, personIds: string[]) {
		let set = extraCast.get(storyId);
		if (!set) {
			set = new Set();
			extraCast.set(storyId, set);
		}
		for (const id of personIds) set.add(id);
	}

	function validateCustomLabelsJson(raw: string | null | undefined): string {
		const trimmed = normOpt(raw);
		if (!trimmed) return "{}";
		try {
			const parsed: unknown = JSON.parse(trimmed);
			if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
				validationError("customLabelsJson must be a JSON object");
			}
			return trimmed;
		} catch (e) {
			if (e && typeof e === "object" && "code" in e) throw e;
			validationError("customLabelsJson must be valid JSON");
		}
	}

	function validateCanonicalChannelIfPair(channel: string, audienceIds: string[], actorIds: string[]) {
		for (const prefix of ["dm", "letter"] as const) {
			const marker = `${prefix}:p_`;
			if (channel.startsWith(marker)) {
				const uniqueAud = dedupeSorted(audienceIds);
				if (uniqueAud.length !== 2) {
					validationError(`Canonical ${prefix} channel requires exactly 2 distinct audienceIds`);
				}
				const expected = canonicalPairChannel(prefix, uniqueAud[0], uniqueAud[1]);
				if (channel !== expected) {
					validationError(`Non-canonical ${prefix} channel "${channel}" for audience [${uniqueAud.join(", ")}]`);
				}
				for (const actorId of actorIds) {
					if (!uniqueAud.includes(actorId)) {
						validationError(`Actor "${actorId}" is not a participant of ${channel}`);
					}
				}
			}
		}
	}

	function computeUnreadCount(storyId: string, channel: string, viewerId: string, lastReadSeq: string): number {
		const threshold = BigInt(lastReadSeq);
		return phase1
			.getTimelineSnapshot(storyId)
			.events.filter(
				ev =>
					ev.channel === channel &&
					!ev.deleted &&
					!ev.purged &&
					ev.audienceIds.includes(viewerId) &&
					BigInt(ev.seq) > threshold,
			).length;
	}

	function lastMessage(storyId: string, channel: string, viewerId: string) {
		const last = phase1.getTimelineSnapshot(storyId).events.findLast(e => e.channel === channel && !e.deleted && !e.purged && e.audienceIds.includes(viewerId) && !["variables", "caught_up", "illustration"].includes(e.kind));
		return last ? { seq: last.seq, body: last.body } : null;
	}

	function buildChapters(storyId: string, viewerId: string, eraSkin: EraSkin): ReadViewChapter[] {
		const visible = phase1
			.getTimelineSnapshot(storyId)
			.events.filter(ev => !ev.deleted && !ev.purged && ev.audienceIds.includes(viewerId))
			.sort((a, b) => {
				const ta = BigInt(a.atMs);
				const tb = BigInt(b.atMs);
				if (ta !== tb) return ta < tb ? -1 : 1;
				const sa = BigInt(a.seq);
				const sb = BigInt(b.seq);
				return sa < sb ? -1 : sa > sb ? 1 : 0;
			});

		const chapters: ReadViewChapter[] = [];
		let prev: EventRecord | null = null;

		for (const ev of visible) {
			const storyDate = storyDateOf(ev.atMs);
			const shouldSplit =
				!prev ||
				storyDateOf(prev.atMs) !== storyDate ||
				BigInt(ev.atMs) - BigInt(prev.atMs) >= FOUR_HOURS_MS ||
				ev.kind === "transition";

			if (shouldSplit) {
				const idx = chapters.length;
				chapters.push({
					chapterIndex: idx,
					title: `Chapter ${idx + 1} — ${storyDate}`,
					storyDate,
					startSeq: ev.seq,
					endSeq: ev.seq,
					items: [],
				});
			}

			const chapter = chapters[chapters.length - 1];
			chapter.endSeq = ev.seq;
			const item: ReadViewItem = {
				event: structuredClone(ev),
				renderStyle: renderStyleFor(ev.channel, ev.kind, eraSkin),
				chapterIndex: chapter.chapterIndex,
			};
			chapter.items.push(item);
			prev = ev;
		}
		return chapters;
	}

	function lastActivityMsFor(storyId: string, channel: string, actorId: string): bigint | null {
		let maxMs: bigint | null = null;
		for (const ev of scheduledEvents) {
			if (ev.storyId !== storyId || ev.channel !== channel || ev.actorId !== actorId) continue;
			let ts: string | null = null;
			if (ev.status === "delivered") ts = ev.deliveredAtMs;
			else if (ev.status === "dispatched") ts = ev.dispatchedAtMs ?? ev.claimedAtMs;
			if (ts) {
				const big = BigInt(ts);
				if (maxMs === null || big > maxMs) maxMs = big;
			}
		}
		return maxMs;
	}

	function activeCountToday(storyId: string, todayUtc: string, excludeId?: string): number {
		return scheduledEvents.filter(ev => {
			if (ev.storyId !== storyId || ev.id === excludeId) return false;
			if (ev.status === "delivered" && ev.quotaDayUtc === todayUtc) return true;
			if (ev.status === "dispatched" && (ev.quotaDayUtc === todayUtc || ev.quotaDayUtc === null)) return true;
			return false;
		}).length;
	}

	function runProactiveDeliverTask(task: Task, ev: InternalScheduledEvent) {
		const attemptId = "proactive-attempt-" + bridge.nextSerial();
		task.status = "running";
		task.version = nextBig(task.version);
		task.activeAttemptId = attemptId;
		task.attempts.push({
			id: attemptId,
			taskId: task.id,
			attemptNo: task.attempts.length + 1,
			status: "running",
			dispatchState: "not_dispatched",
			checkpointSeq: "0",
			checkpointText: null,
			startedAtMs: nowMs(),
			finishedAtMs: null,
			error: null,
		});
		bridge.changed(task);

		bridge.timers.set(
			task.id,
			setTimeout(() => {
				if (task.activeAttemptId !== attemptId || ev.status !== "dispatched") return;
				const ts = nowMs();
				const nowBig = BigInt(ts);
				const todayUtc = (nowBig / DAY_MS).toString();
				const policy = policies.get(ev.storyId) ?? defaultPolicy(ev.storyId);
				const storyRoutines = routines.filter(r => r.storyId === ev.storyId && r.personId === ev.actorId);
				const story = phase1.getStory(ev.storyId);
				const routineStatus = story
					? evaluateRoutineAt(storyRoutines, BigInt(story.clock.effectiveClockAtMs), ev.channel)
					: "free";

				let skipReason: string | null = null;
				if (!policy.enabled) skipReason = "policy_disabled";
				else if (inQuietHours(nowBig, policy.quietStartMinute, policy.quietEndMinute)) skipReason = "quiet_hours";
				else if (routineStatus !== "free") skipReason = `routine_${routineStatus}`;
				else if (activeCountToday(ev.storyId, todayUtc, ev.id) >= policy.maxDailyProactive) skipReason = "daily_cap";

				if (skipReason) {
					ev.status = "skipped";
					ev.triggerReason = skipReason;
					ev.updatedAtMs = ts;
					const outcome: ProactiveDeliverOutcomePayload = {
						scheduledEventId: ev.id,
						storyId: ev.storyId,
						channel: ev.channel,
						status: "skipped",
						deliveredEventSeq: null,
						skipReason,
						settledMicrousd: "0",
					};
					task.resultText = JSON.stringify(outcome);
					bridge.finish(task, "completed");
					return;
				}

				ev.dispatchedAtMs = ts;
				ev.quotaDayUtc = todayUtc;
				const delivered = phase1.appendInternalEvent({
					storyId: ev.storyId,
					uid: `proactive-${ev.id}-${bridge.nextSerial()}`,
					channel: ev.channel,
					kind: "assistant",
					actorId: ev.actorId,
					body: `[proactive:${ev.kind}] Checking in on ${ev.channel}.`,
					audienceIds: ev.audienceIds,
					metaJson: JSON.stringify({ scheduledEventId: ev.id, kind: ev.kind }),
				});
				ev.status = "delivered";
				ev.deliveredEventSeq = delivered.seq;
				ev.deliveredAtMs = ts;
				ev.updatedAtMs = ts;

				const outcome: ProactiveDeliverOutcomePayload = {
					scheduledEventId: ev.id,
					storyId: ev.storyId,
					channel: ev.channel,
					status: "delivered",
					deliveredEventSeq: delivered.seq,
					skipReason: null,
					settledMicrousd: "95",
				};
				task.resultText = JSON.stringify(outcome);
				bridge.finish(task, "completed");
			}, 15),
		);
	}

	return {
		surfaceSetEraV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			checkStoryExists(storyId);
			if (!ERA_SKINS.has(input.eraSkin)) {
				validationError(`Unsupported eraSkin "${input.eraSkin}"`);
			}
			const customLabelsJson = validateCustomLabelsJson(input.customLabelsJson);
			const next: StoryEraSettings = {
				storyId,
				eraSkin: input.eraSkin,
				customLabelsJson,
				updatedAtMs: nowMs(),
			};
			eraSettings.set(storyId, next);
			return structuredClone(next);
		},

		surfaceUpsertThreadV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			const story = checkStoryExists(storyId);
			const title = requireText(input.title, "title");
			if (!SURFACE_KINDS.has(input.surfaceKind)) {
				validationError(`Unsupported surfaceKind "${input.surfaceKind}"`);
			}
			const rawChannel = requireText(input.channel, "channel");
			const prefix = `${input.surfaceKind}:`;
			if (!rawChannel.startsWith(prefix) || rawChannel.length <= prefix.length) {
				validationError(`channel "${rawChannel}" must start with "${prefix}"`);
			}
			const participants = dedupeSorted(input.participantIds);
			if (participants.length === 0) {
				validationError("participantIds must contain at least one person ID");
			}
			for (const pid of participants) checkActivePerson(pid, "participantIds");

			let channel = rawChannel;
			if (input.surfaceKind === "dm" || input.surfaceKind === "letter") {
				if (participants.length !== 2) {
					validationError(`${input.surfaceKind} thread requires exactly 2 distinct participants`);
				}
				const canon = canonicalPairChannel(input.surfaceKind, participants[0], participants[1]);
				if (rawChannel.startsWith(`${input.surfaceKind}:p_`) && rawChannel !== canon) {
					validationError(`Non-canonical ${input.surfaceKind} channel "${rawChannel}" (expected "${canon}")`);
				}
				channel = canon;
			}

			addStoryCast(storyId, participants);
			const ts = nowMs();

			let target: (typeof threads)[number] | undefined;
			const explicitId = normOpt(input.id);
			if (explicitId) {
				target = threads.find(t => t.id === explicitId && t.storyId === storyId && t.deletedAtMs === null);
				if (!target) throw structuredClone(phase5Fixtures.errors.threadNotFound);
				target.channel = channel;
				target.surfaceKind = input.surfaceKind;
				target.title = title;
				target.participantIds = participants;
				target.muted = Boolean(input.muted);
				target.updatedAtMs = ts;
			} else {
				const existing = threads.find(t => t.storyId === storyId && t.channel === channel && t.deletedAtMs === null);
				if (existing) {
					existing.title = title;
					existing.participantIds = participants;
					existing.muted = Boolean(input.muted);
					existing.updatedAtMs = ts;
					target = existing;
				} else {
					target = {
						id: `thread-${++threadSerial}`,
						storyId,
						channel,
						surfaceKind: input.surfaceKind,
						title,
						participantIds: participants,
						muted: Boolean(input.muted),
						createdAtMs: ts,
						updatedAtMs: ts,
						deletedAtMs: null,
					};
					threads.push(target);
				}
			}

			const viewerId = story.personaId && participants.includes(story.personaId) ? story.personaId : participants[0];
			const lastReadSeq = threadReadStates.get(readStateKey(storyId, target.id, viewerId)) ?? "0";
			return {
				id: target.id,
				storyId: target.storyId,
				channel: target.channel,
				surfaceKind: target.surfaceKind,
				title: target.title,
				participantIds: [...target.participantIds],
				muted: target.muted,
				unreadCount: computeUnreadCount(storyId, target.channel, viewerId, lastReadSeq),
				lastReadSeq,
				lastMessage: lastMessage(storyId, target.channel, viewerId),
				createdAtMs: target.createdAtMs,
				updatedAtMs: target.updatedAtMs,
			};
		},

		surfaceListThreadsV1: async (storyId, viewerId) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			checkStoryExists(sid);
			const vid = requireText(viewerId, "viewerId");
			checkActivePerson(vid, "viewerId");
			const cast = getStoryCast(sid);
			if (!cast.has(vid)) {
				validationError(`viewerId "${vid}" is not in story cast for "${sid}"`);
			}

			return threads
				.filter(t => t.storyId === sid && t.deletedAtMs === null && t.participantIds.includes(vid))
				.sort((a, b) => {
					const ta = BigInt(a.updatedAtMs);
					const tb = BigInt(b.updatedAtMs);
					if (ta !== tb) return ta > tb ? -1 : 1;
					return a.id.localeCompare(b.id);
				})
				.map(t => {
					const lastReadSeq = threadReadStates.get(readStateKey(sid, t.id, vid)) ?? "0";
					return {
						id: t.id,
						storyId: t.storyId,
						channel: t.channel,
						surfaceKind: t.surfaceKind,
						title: t.title,
						participantIds: [...t.participantIds],
						muted: t.muted,
						unreadCount: computeUnreadCount(sid, t.channel, vid, lastReadSeq),
						lastReadSeq,
						lastMessage: lastMessage(sid, t.channel, vid),
						createdAtMs: t.createdAtMs,
						updatedAtMs: t.updatedAtMs,
					};
				});
		},

		surfaceHandoffToSceneV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			const story = checkStoryExists(storyId);
			const fromChannel = requireText(input.fromChannel, "fromChannel");
			if (fromChannel === "scene") {
				validationError("fromChannel must not be 'scene'");
			}
			const speakers = dedupeSorted(input.speakerIds);
			if (speakers.length === 0) {
				validationError("speakerIds must contain at least one ID");
			}
			const fullDestinationAudience = dedupeSorted([
				...speakers,
				...input.audienceIds,
				...(story.personaId ? [story.personaId] : []),
			]);
			const cast = getStoryCast(storyId);
			for (const pid of fullDestinationAudience) {
				checkActivePerson(pid, "audienceIds");
				if (!cast.has(pid)) {
					validationError(`Person "${pid}" is not in story cast for "${storyId}"`);
				}
			}

			const maxEvents = Math.max(1, Math.floor(input.maxBridgeEvents ?? 6));
			const eligible = phase1
				.getTimelineSnapshot(storyId)
				.events.filter(ev => ev.channel === fromChannel && !ev.deleted && !ev.purged)
				.filter(ev => fullDestinationAudience.every(v => ev.audienceIds.includes(v)))
				.sort((a, b) => (BigInt(a.seq) < BigInt(b.seq) ? -1 : BigInt(a.seq) > BigInt(b.seq) ? 1 : 0));

			const previewEvents = eligible.slice(-maxEvents).map(ev => structuredClone(ev));
			const handoffSummary = normOpt(input.summaryNote) ?? `Transitioned from ${fromChannel}`;

			if (!input.confirm) {
				return {
					confirmed: false,
					fromChannel,
					previewEvents,
					handoffSummary,
					bridgeEvent: null,
				};
			}

			const sourceSeqs = previewEvents.map(ev => ev.seq);
			const upToSeq = sourceSeqs.length > 0 ? sourceSeqs[sourceSeqs.length - 1] : "0";
			const bridgeEvent = await phase1.handlers.storyAppendEventV1({
				storyId,
				channel: "scene",
				kind: "transition",
				actorId: story.personaId,
				place: normOpt(input.targetPlace),
				body: handoffSummary,
				audienceIds: fullDestinationAudience,
				metaJson: JSON.stringify({
					handoffFromChannel: fromChannel,
					handoffUpToSeq: upToSeq,
					handoffSourceSeqs: sourceSeqs,
				}),
			});

			return {
				confirmed: true,
				fromChannel,
				previewEvents,
				handoffSummary,
				bridgeEvent,
			};
		},

		readViewGetV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			checkStoryExists(storyId);
			const viewerId = requireText(input.viewerId, "viewerId");
			checkActivePerson(viewerId, "viewerId");

			const eraSkin = eraSettings.get(storyId)?.eraSkin ?? "modern";
			const chapters = buildChapters(storyId, viewerId, eraSkin);
			const visibleBySeq = new Map<string, EventRecord>();
			const seqToChapter = new Map<string, number>();
			for (const ch of chapters) {
				for (const item of ch.items) {
					visibleBySeq.set(item.event.seq, item.event);
					seqToChapter.set(item.event.seq, ch.chapterIndex);
				}
			}

			const visibleAnnotations = annotations
				.filter(ann => ann.storyId === storyId && ann.viewerId === viewerId && ann.deletedAtMs === null)
				.filter(ann => {
					const ev = visibleBySeq.get(ann.eventSeq);
					if (!ev) return false;
					if (ann.kind === "highlight" && ann.eventRev !== ev.rev) return false;
					return true;
				})
				.map(stripAnnotation);

			let progress = readProgress.get(progressKey(storyId, viewerId)) ?? null;
			if (progress) {
				const target = BigInt(progress.lastReadSeq);
				if (target > 0n && !visibleBySeq.has(progress.lastReadSeq)) {
					let clamped = "0";
					let clampedChapter = 0;
					for (const [seqStr, chIdx] of seqToChapter) {
						if (BigInt(seqStr) <= target && BigInt(seqStr) > BigInt(clamped)) {
							clamped = seqStr;
							clampedChapter = chIdx;
						}
					}
					progress = {
						...progress,
						lastReadSeq: clamped,
						chapterIndex: clampedChapter,
					};
				} else if (target > 0n) {
					progress = {
						...progress,
						chapterIndex: seqToChapter.get(progress.lastReadSeq) ?? 0,
					};
				}
			}

			return {
				storyId,
				viewerId,
				eraSkin,
				chapters,
				annotations: visibleAnnotations,
				progress: progress ? structuredClone(progress) : null,
			};
		},

		readAnnotationsListV1: async (storyId, viewerId, kind) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			const story = checkStoryExists(sid);
			const vid = requireText(viewerId, "viewerId");
			checkActivePerson(vid, "viewerId");
			if (story.personaId && story.personaId !== vid) {
				validationError(`viewerId "${vid}" is not the active persona for "${sid}"`);
			}
			const visibleBySeq = new Map(
				phase1
					.getTimelineSnapshot(sid)
					.events.filter(ev => !ev.deleted && !ev.purged && ev.audienceIds.includes(vid))
					.map(ev => [ev.seq, ev] as const),
			);
			return annotations
				.filter(
					ann =>
						ann.storyId === sid &&
						ann.viewerId === vid &&
						ann.deletedAtMs === null &&
						(!kind || ann.kind === kind),
				)
				.filter(ann => {
					const ev = visibleBySeq.get(ann.eventSeq);
					if (!ev) return false;
					if (ann.kind === "highlight" && ann.eventRev !== ev.rev) return false;
					return true;
				})
				.sort((a, b) => Number(BigInt(a.eventSeq) - BigInt(b.eventSeq)) || a.id.localeCompare(b.id))
				.map(stripAnnotation);
		},

		readAnnotationDeleteV1: async input => {
			requireStoryReady();
			const sid = requireText(input.storyId, "storyId");
			checkStoryExists(sid);
			const vid = requireText(input.viewerId, "viewerId");
			const aid = requireText(input.annotationId, "annotationId");
			const found = annotations.find(
				a => a.id === aid && a.storyId === sid && a.viewerId === vid && a.deletedAtMs === null,
			);
			if (found) {
				found.deletedAtMs = nowMs();
				found.updatedAtMs = found.deletedAtMs;
			}
			return null;
		},

		readAnnotationUpsertV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			checkStoryExists(storyId);
			const viewerId = requireText(input.viewerId, "viewerId");
			checkActivePerson(viewerId, "viewerId");
			const eventSeq = parseNonNegativeBigInt(requireText(input.eventSeq, "eventSeq"), "eventSeq").toString();
			if (!ANNOTATION_KINDS.has(input.kind)) {
				validationError(`Unsupported annotation kind "${input.kind}"`);
			}

			const ev = phase1.getEffectiveEvent(storyId, eventSeq);
			if (!ev) {
				throw { code: "EVENT_NOT_FOUND", message: `Event ${eventSeq} not found on ${storyId}`, retryable: false } satisfies IpcErrorV1;
			}
			if (!ev.audienceIds.includes(viewerId)) {
				validationError(`viewerId "${viewerId}" is not authorized to annotate event #${eventSeq}`);
			}

			let startOffset = input.startOffset ?? null;
			let endOffset = input.endOffset ?? null;
			if (input.kind === "highlight") {
				const charLen = [...ev.body].length;
				if (
					startOffset === null ||
					endOffset === null ||
					startOffset < 0 ||
					endOffset <= startOffset ||
					endOffset > charLen
				) {
					validationError(`Highlight offsets must satisfy 0 <= startOffset < endOffset <= ${charLen}`);
				}
			} else {
				startOffset = null;
				endOffset = null;
			}

			const color = normOpt(input.color) ?? "amber";
			const note = (input.note ?? "").trim();
			const ts = nowMs();

			const explicitId = normOpt(input.id);
			if (explicitId) {
				const existing = annotations.find(a => a.id === explicitId);
				if (existing) {
					if (existing.storyId !== storyId || existing.viewerId !== viewerId) {
						validationError(`Annotation "${explicitId}" belongs to another story or viewer`);
					}
					existing.eventSeq = eventSeq;
					existing.eventRev = ev.rev;
					existing.kind = input.kind;
					existing.startOffset = startOffset;
					existing.endOffset = endOffset;
					existing.color = color;
					existing.note = note;
					existing.updatedAtMs = ts;
					existing.deletedAtMs = null;
					return stripAnnotation(existing);
				}
			}

			const created: InternalAnnotation = {
				id: explicitId ?? `ann-${String(++annSerial).padStart(3, "0")}`,
				storyId,
				viewerId,
				eventSeq,
				eventRev: ev.rev,
				kind: input.kind,
				startOffset,
				endOffset,
				color,
				note,
				createdAtMs: ts,
				updatedAtMs: ts,
				deletedAtMs: null,
			};
			annotations.push(created);
			return stripAnnotation(created);
		},

		readProgressSetV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			checkStoryExists(storyId);
			const viewerId = requireText(input.viewerId, "viewerId");
			checkActivePerson(viewerId, "viewerId");
			const lastReadSeqBig = parseNonNegativeBigInt(requireText(input.lastReadSeq, "lastReadSeq"), "lastReadSeq");
			const lastReadSeq = lastReadSeqBig.toString();

			if (lastReadSeqBig > 0n) {
				const ev = phase1.getEffectiveEvent(storyId, lastReadSeq);
				if (!ev || !ev.audienceIds.includes(viewerId)) {
					validationError(`Event #${lastReadSeq} is not visible to viewer "${viewerId}"`);
				}
			}

			const progress: ReadProgress = {
				storyId,
				viewerId,
				lastReadSeq,
				chapterIndex: Math.max(0, Math.floor(input.chapterIndex)),
				updatedAtMs: nowMs(),
			};
			readProgress.set(progressKey(storyId, viewerId), progress);

			// Advance viewer-scoped thread_read_states only for threads this viewer participates in.
			for (const t of threads) {
				if (t.storyId !== storyId || t.deletedAtMs !== null || !t.participantIds.includes(viewerId)) continue;
				const key = readStateKey(storyId, t.id, viewerId);
				const prev = BigInt(threadReadStates.get(key) ?? "0");
				if (lastReadSeqBig > prev) {
					threadReadStates.set(key, lastReadSeq);
				}
			}

			return structuredClone(progress);
		},

		scheduleUpsertRoutineV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			checkStoryExists(storyId);
			const personId = requireText(input.personId, "personId");
			checkActivePerson(personId, "personId");
			if (!ROUTINE_STATUSES.has(input.status)) {
				validationError(`Unsupported routine status "${input.status}"`);
			}
			const weekdayMask = Math.floor(input.weekdayMask);
			if (weekdayMask < 1 || weekdayMask > 127) {
				validationError("weekdayMask must be between 1 and 127");
			}
			const startMinute = Math.floor(input.startMinute);
			const endMinute = Math.floor(input.endMinute);
			if (startMinute < 0 || startMinute > 1439 || endMinute < 1 || endMinute > 1440 || endMinute <= startMinute) {
				validationError("startMinute must be 0..1439, endMinute 1..1440, and endMinute > startMinute");
			}
			const channelScope = normOpt(input.channelScope) ?? "*";
			const ts = nowMs();

			const explicitId = normOpt(input.id);
			if (explicitId) {
				const existing = routines.find(r => r.id === explicitId && r.storyId === storyId);
				if (existing) {
					existing.personId = personId;
					existing.channelScope = channelScope;
					existing.weekdayMask = weekdayMask;
					existing.startMinute = startMinute;
					existing.endMinute = endMinute;
					existing.status = input.status;
					existing.place = input.place.trim();
					existing.label = input.label.trim();
					existing.updatedAtMs = ts;
					const { precedenceKey: _pk, ...pub } = existing;
					return structuredClone(pub);
				}
			}

			const id = explicitId ?? `rout-${String(++routineSerial).padStart(3, "0")}`;
			const created: InternalRoutine = {
				id,
				precedenceKey: `${String(routineSerial).padStart(4, "0")}-${id}`,
				storyId,
				personId,
				channelScope,
				weekdayMask,
				startMinute,
				endMinute,
				status: input.status,
				place: input.place.trim(),
				label: input.label.trim(),
				updatedAtMs: ts,
			};
			routines.push(created);
			const { precedenceKey: _pk, ...pub } = created;
			return structuredClone(pub);
		},

		scheduleGetProactivePolicyV1: async storyId => {
			requireStoryReady();
			return structuredClone(policies.get(storyId) ?? defaultPolicy(storyId));
		},

		scheduleSetProactivePolicyV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			checkStoryExists(storyId);
			const quietStartMinute = Math.floor(input.quietStartMinute);
			const quietEndMinute = Math.floor(input.quietEndMinute);
			if (quietStartMinute < 0 || quietStartMinute > 1439 || quietEndMinute < 0 || quietEndMinute > 1439) {
				validationError("quietStartMinute and quietEndMinute must be between 0 and 1439");
			}
			const minCooldownMs = parseNonNegativeBigInt(input.minCooldownMs, "minCooldownMs").toString();
			const busyDebounceMs = parseNonNegativeBigInt(input.busyDebounceMs, "busyDebounceMs").toString();
			const maxDailyProactive = Math.floor(input.maxDailyProactive);
			if (maxDailyProactive < 0) validationError("maxDailyProactive must be >= 0");
			const chattinessMilli = Math.floor(input.chattinessMilli);
			if (chattinessMilli < 0 || chattinessMilli > 1000) {
				validationError("chattinessMilli must be between 0 and 1000");
			}

			const next: ProactivePolicy = {
				storyId,
				enabled: Boolean(input.enabled),
				quietStartMinute,
				quietEndMinute,
				minCooldownMs,
				busyDebounceMs,
				maxDailyProactive,
				chattinessMilli,
				failing: false,
				updatedAtMs: nowMs(),
			};
			policies.set(storyId, next);
			return structuredClone(next);
		},

		scheduleEvaluateAndEnqueueV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			const story = checkStoryExists(storyId);

			// Production IPC rejects explicit clock/roll overrides.
			if (input.nowRealMs !== null && input.nowRealMs !== undefined) {
				validationError("nowRealMs override is rejected in production IPC");
			}
			if (input.deterministicRollMilli !== null && input.deterministicRollMilli !== undefined) {
				validationError("deterministicRollMilli override is rejected in production IPC");
			}

			const nowReal = BigInt(Date.now());
			const ts = nowReal.toString();
			const policy = policies.get(storyId) ?? defaultPolicy(storyId);
			const storyClockMs = BigInt(story.clock.effectiveClockAtMs);

			if (input.mode === "poll_due") {
				const due = scheduledEvents.filter(
					ev => ev.storyId === storyId && ev.status === "pending" && BigInt(ev.realDueAtMs) <= nowReal,
				);
				const submittedTasks: TaskSubmitResult[] = [];
				let firstClaimed: ScheduledEvent | null = null;
				for (const ev of due) {
					const requestId = `proactive:${ev.id}`;
					ev.status = "dispatched";
					ev.requestId = requestId;
					ev.claimedAtMs = ts;
					ev.updatedAtMs = ts;

					const task: Task = {
						id: "mock-proactive-" + bridge.nextSerial(),
						requestId,
						taskType: "proactive_deliver_v1",
						scopeKey: `story:${ev.storyId}:${ev.channel}`,
						specVersion: 1,
						status: "pending",
						version: "1",
						activeAttemptId: null,
						hasUnresolvedEffect: false,
						resultText: null,
						error: null,
						attempts: [],
						createdAtMs: ts,
						updatedAtMs: ts,
						keepEligibility: null,
					};
					ev.taskId = task.id;
					if (!firstClaimed) firstClaimed = stripScheduledEvent(ev);
					bridge.registerRunner(requestId, t => runProactiveDeliverTask(t, ev));
					bridge.snapshot.tasks.unshift(task);
					bridge.changed(task);
					bridge.schedule();
					submittedTasks.push({ task: structuredClone(task), deduplicated: false });
				}
				return {
					decision: submittedTasks.length > 0 ? "dispatched" : "none_due",
					routineStatus: "free",
					scheduledEvent: firstClaimed,
					submittedTasks,
				};
			}

			const channel = requireText(input.channel, "channel");
			const actorId = requireText(input.actorId, "actorId");
			const profileId = requireText(input.profileId, "profileId");
			checkActivePerson(actorId, "actorId");
			const audienceIds = dedupeSorted(input.audienceIds);
			if (!audienceIds.includes(actorId)) {
				validationError(`actorId "${actorId}" must be included in audienceIds`);
			}
			const cast = getStoryCast(storyId);
			for (const pid of audienceIds) {
				checkActivePerson(pid, "audienceIds");
				if (!cast.has(pid)) validationError(`Person "${pid}" is not in story cast for "${storyId}"`);
			}
			validateCanonicalChannelIfPair(channel, audienceIds, [actorId]);

			const personRoutines = routines.filter(r => r.storyId === storyId && r.personId === actorId);
			const routineStatus = evaluateRoutineAt(personRoutines, storyClockMs, channel);

			if (input.mode === "busy_wake") {
				const activeWake = scheduledEvents.find(
					ev =>
						ev.storyId === storyId &&
						ev.channel === channel &&
						ev.actorId === actorId &&
						ev.kind === "delayed_reply" &&
						(ev.status === "pending" || ev.status === "dispatched"),
				);
				if (activeWake?.status === "dispatched") {
					return {
						decision: "cooldown_active",
						routineStatus,
						scheduledEvent: stripScheduledEvent(activeWake),
						submittedTasks: [],
					};
				}
				if (activeWake?.status === "pending") {
					activeWake.nudgeCount += 1;
					activeWake.realDueAtMs = (nowReal + BigInt(policy.busyDebounceMs)).toString();
					activeWake.dueAtMs = (storyClockMs + BigInt(policy.busyDebounceMs)).toString();
					activeWake.lastWakeAtMs = ts;
					activeWake.updatedAtMs = ts;
					return {
						decision: "coalesced",
						routineStatus,
						scheduledEvent: stripScheduledEvent(activeWake),
						submittedTasks: [],
					};
				}

				const lastActivity = lastActivityMsFor(storyId, channel, actorId);
				if (lastActivity !== null && nowReal - lastActivity < BigInt(policy.minCooldownMs)) {
					return {
						decision: "cooldown_active",
						routineStatus,
						scheduledEvent: null,
						submittedTasks: [],
					};
				}

				const wakeEvent: InternalScheduledEvent = {
					id: `sched-${String(++schedSerial).padStart(3, "0")}`,
					storyId,
					channel,
					kind: "delayed_reply",
					actorId,
					audienceIds,
					profileId,
					modelOverride: normOpt(input.modelOverride),
					dueAtMs: (storyClockMs + BigInt(policy.busyDebounceMs)).toString(),
					realDueAtMs: (nowReal + BigInt(policy.busyDebounceMs)).toString(),
					status: "pending",
					triggerReason: "busy_wake",
					taskId: null,
					deliveredEventSeq: null,
					nudgeCount: 1,
					createdAtMs: ts,
					updatedAtMs: ts,
					requestId: null,
					claimedAtMs: null,
					dispatchedAtMs: null,
					deliveredAtMs: null,
					quotaDayUtc: null,
					lastWakeAtMs: ts,
				};
				scheduledEvents.push(wakeEvent);
				return {
					decision: "allowed_scheduled",
					routineStatus,
					scheduledEvent: stripScheduledEvent(wakeEvent),
					submittedTasks: [],
				};
			}

			// mode === "evaluate_proactive"
			if (!policy.enabled) {
				return { decision: "policy_disabled", routineStatus, scheduledEvent: null, submittedTasks: [] };
			}
			if (routineStatus !== "free") {
				return { decision: `routine_${routineStatus}`, routineStatus, scheduledEvent: null, submittedTasks: [] };
			}
			if (inQuietHours(nowReal, policy.quietStartMinute, policy.quietEndMinute)) {
				return { decision: "quiet_hours", routineStatus, scheduledEvent: null, submittedTasks: [] };
			}
			const lastActivity = lastActivityMsFor(storyId, channel, actorId);
			if (lastActivity !== null && nowReal - lastActivity < BigInt(policy.minCooldownMs)) {
				return { decision: "cooldown_active", routineStatus, scheduledEvent: null, submittedTasks: [] };
			}
			const todayUtc = (nowReal / DAY_MS).toString();
			if (activeCountToday(storyId, todayUtc) >= policy.maxDailyProactive) {
				return { decision: "daily_cap", routineStatus, scheduledEvent: null, submittedTasks: [] };
			}

			const kind: ScheduledEventKind = input.kind ?? "proactive_dm";
			const created: InternalScheduledEvent = {
				id: `sched-${String(++schedSerial).padStart(3, "0")}`,
				storyId,
				channel,
				kind,
				actorId,
				audienceIds,
				profileId,
				modelOverride: normOpt(input.modelOverride),
				dueAtMs: storyClockMs.toString(),
				realDueAtMs: ts,
				status: "pending",
				triggerReason: "routine_free",
				taskId: null,
				deliveredEventSeq: null,
				nudgeCount: 0,
				createdAtMs: ts,
				updatedAtMs: ts,
				requestId: null,
				claimedAtMs: null,
				dispatchedAtMs: null,
				deliveredAtMs: null,
				quotaDayUtc: null,
				lastWakeAtMs: null,
			};
			scheduledEvents.push(created);
			return {
				decision: "allowed_scheduled",
				routineStatus,
				scheduledEvent: stripScheduledEvent(created),
				submittedTasks: [],
			};
		},

		scheduleListEventsV1: async (storyId, includeTerminal) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			checkStoryExists(sid);
			return scheduledEvents
				.filter(ev => ev.storyId === sid && (includeTerminal || !isTerminalScheduledStatus(ev.status)))
				.sort((a, b) => {
					const da = BigInt(a.realDueAtMs);
					const db = BigInt(b.realDueAtMs);
					if (da !== db) return da < db ? -1 : 1;
					return a.id.localeCompare(b.id);
				})
				.map(stripScheduledEvent);
		},

		scheduleCancelEventV1: async eventId => {
			requireStoryReady();
			const id = requireText(eventId, "eventId");
			const ev = scheduledEvents.find(e => e.id === id);
			if (!ev) throw structuredClone(phase5Fixtures.errors.scheduledEventNotFound);

			if (ev.status === "pending" || ev.status === "dispatched") {
				if (ev.status === "dispatched" && ev.taskId) {
					const task = bridge.snapshot.tasks.find(t => t.id === ev.taskId);
					if (task && task.taskType === "proactive_deliver_v1" && (task.status === "pending" || task.status === "running")) {
						bridge.finish(task, "cancelled");
					}
				}
				ev.status = "cancelled";
				ev.updatedAtMs = nowMs();
			}
			return stripScheduledEvent(ev);
		},
	};
}
