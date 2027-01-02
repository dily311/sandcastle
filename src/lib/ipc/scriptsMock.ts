import type {
	EventRecordV1_Serialize,
	SendUserMessageInputV1_Deserialize,
	UserScriptBeforeSendInputV1,
	UserScriptBeforeSendResultV1_Serialize,
	UserScriptDeleteInputV1_Deserialize,
	UserScriptExecutionV1_Serialize,
	UserScriptItemV1_Serialize,
	UserScriptListInputV1,
	UserScriptListRunsInputV1_Deserialize,
	UserScriptListV1_Serialize,
	UserScriptRunManualInputV1,
	UserScriptRunV1_Serialize,
	UserScriptSetApprovalInputV1_Deserialize,
	UserScriptSetStoryPauseInputV1_Deserialize,
	UserScriptTestRunInputV1_Deserialize,
	UserScriptUpsertInputV1_Deserialize,
} from "../bindings";

type StoryState = {
	paused: boolean;
	scripts: Map<string, UserScriptItemV1_Serialize>;
	runs: UserScriptRunV1_Serialize[];
};

function digestScript(data: UserScriptUpsertInputV1_Deserialize["data"]): string {
	const raw = JSON.stringify([
		data.logicalId,
		data.language,
		data.code,
		data.hooks,
		data.channels,
		data.watchVars,
		data.permissions,
	]);
	let h1 = 0xdeadbeef;
	let h2 = 0x41c6ce57;
	for (let i = 0; i < raw.length; i++) {
		const ch = raw.charCodeAt(i);
		h1 = Math.imul(h1 ^ ch, 2654435761);
		h2 = Math.imul(h2 ^ ch, 1597334677);
	}
	const hex = ((h1 >>> 0).toString(16).padStart(8, "0") + (h2 >>> 0).toString(16).padStart(8, "0")).repeat(4);
	return hex.slice(0, 64);
}

export function createScriptsMockHandlers(
	requireStoryReady: () => void,
	appendEvent?: (input: {
		storyId: string;
		channel: string;
		kind: string;
		actorId: string | null;
		audienceIds: string[];
		body: string;
		metaJson: string | null;
	}) => Promise<EventRecordV1_Serialize>,
) {
	const stories = new Map<string, StoryState>();
	let serial = 0;

	function stateOf(storyId: string): StoryState {
		let state = stories.get(storyId);
		if (!state) {
			state = { paused: false, scripts: new Map(), runs: [] };
			stories.set(storyId, state);
		}
		return state;
	}

	return {
		userScriptListV1: async (input: UserScriptListInputV1): Promise<UserScriptListV1_Serialize> => {
			requireStoryReady();
			const state = stateOf(input.storyId);
			const scripts = [...state.scripts.values()]
				.sort((a, b) => a.sortOrder - b.sortOrder || a.orderKey.localeCompare(b.orderKey) || a.id.localeCompare(b.id))
				.map(item => structuredClone(item));
			return { scriptsPaused: state.paused, scripts };
		},
		userScriptUpsertV1: async (input: UserScriptUpsertInputV1_Deserialize): Promise<UserScriptItemV1_Serialize> => {
			requireStoryReady();
			const state = stateOf(input.storyId);
			const now = String(Date.now());
			const id = input.scriptId ?? `mock-script-${++serial}`;
			const prev = state.scripts.get(id);
			const currentSha256 = digestScript(input.data);
			const approved = prev ? prev.approved && prev.currentSha256 === currentSha256 : false;
			const item: UserScriptItemV1_Serialize = {
				id,
				storyId: input.storyId,
				name: input.name,
				enabled: input.enabled,
				sortOrder: input.sortOrder,
				orderKey: prev?.orderKey ?? id,
				data: structuredClone(input.data),
				approved,
				needsReapproval: !approved,
				currentSha256,
				createdAtMs: prev?.createdAtMs ?? now,
				updatedAtMs: now,
				lastRun: prev?.lastRun ?? null,
			};
			state.scripts.set(id, item);
			return structuredClone(item);
		},
		userScriptDeleteV1: async (input: UserScriptDeleteInputV1_Deserialize): Promise<null> => {
			requireStoryReady();
			stateOf(input.storyId).scripts.delete(input.scriptId);
			return null;
		},
		userScriptSetApprovalV1: async (input: UserScriptSetApprovalInputV1_Deserialize): Promise<null> => {
			requireStoryReady();
			const item = stateOf(input.storyId).scripts.get(input.scriptId);
			if (!item) throw { code: "LIBRARY_ITEM_NOT_FOUND", message: "Script not found" };
			if (input.approve && item.currentSha256 !== input.expectedSha256) {
				throw { code: "SCRIPT_HASH_MISMATCH", message: "Script hash changed" };
			}
			item.approved = input.approve;
			item.needsReapproval = !input.approve;
			return null;
		},
		userScriptSetStoryPauseV1: async (input: UserScriptSetStoryPauseInputV1_Deserialize): Promise<null> => {
			requireStoryReady();
			stateOf(input.storyId).paused = input.paused;
			return null;
		},
		userScriptListRunsV1: async (input: UserScriptListRunsInputV1_Deserialize): Promise<UserScriptRunV1_Serialize[]> => {
			requireStoryReady();
			const runs = stateOf(input.storyId).runs.filter(r => !input.channel || r.channel === input.channel);
			return structuredClone(runs.slice(0, input.limit));
		},
		userScriptTestRunV1: async (input: UserScriptTestRunInputV1_Deserialize): Promise<UserScriptExecutionV1_Serialize> => {
			requireStoryReady();
			const vars = input.vars ?? {};
			const hpBefore = typeof vars["체력"] === "number" ? vars["체력"] : 40;
			const hasAdd40 = (input.data?.code ?? "").includes("40");
			const hpAfter = hasAdd40 ? Math.min(100, hpBefore + 40) : hpBefore;
			const variables =
				hasAdd40
					? [{ key: "체력", before: hpBefore, after: hpAfter }]
					: [];
			return {
				results: [
					{
						scriptId: input.scriptId ?? "preview",
						status: "ok",
						durationMs: 1,
						effects: hasAdd40 ? [{ type: "set", key: "체력", value: hpAfter }] : [],
						promptBytes: 0,
						reason: null,
					},
				],
				variables,
				promptPreview: "",
				promptBytes: 0,
				estimatedTokens: 0,
				durationMs: 1,
			};
		},
		userScriptRunManualV1: async (input: UserScriptRunManualInputV1): Promise<UserScriptExecutionV1_Serialize> => {
			requireStoryReady();
			const state = stateOf(input.storyId);
			const item = state.scripts.get(input.scriptId);
			if (!item) throw { code: "LIBRARY_ITEM_NOT_FOUND", message: "Script not found" };
			if (!item.approved) throw { code: "SCRIPT_UNAPPROVED", message: "Script not approved" };
			const run: UserScriptRunV1_Serialize = {
				id: `mock-run-${++serial}`,
				storyId: input.storyId,
				scriptId: item.id,
				logicalScriptId: item.data.logicalId,
				scriptVersion: item.currentSha256.slice(0, 16),
				hook: "manual",
				channel: input.channel,
				triggerKey: `manual:${serial}`,
				causeSeq: null,
				status: "ok",
				durationMs: "1",
				summaryJson: "{}",
				createdAtMs: String(Date.now()),
			};
			state.runs.unshift(run);
			item.lastRun = run;
			return {
				results: [
					{
						scriptId: item.id,
						status: "ok",
						durationMs: 1,
						effects: [],
						promptBytes: 0,
						reason: null,
					},
				],
				variables: [],
				promptPreview: "",
				promptBytes: 0,
				estimatedTokens: 0,
				durationMs: 1,
			};
		},
		userScriptBeforeSendV1: async (_input: UserScriptBeforeSendInputV1): Promise<UserScriptBeforeSendResultV1_Serialize> => {
			requireStoryReady();
			return {
				decision: "allow",
				draftText: null,
				literalDraft: false,
				cancelReason: null,
				notices: [],
				results: [],
			};
		},
		sendUserMessageV1: async (input: SendUserMessageInputV1_Deserialize): Promise<EventRecordV1_Serialize> => {
			requireStoryReady();
			const meta: Record<string, unknown> = {};
			if (input.literalDraft) meta.literalDraft = true;
			if (input.attachments && input.attachments.length > 0) meta.attachments = input.attachments;
			const metaJson = Object.keys(meta).length > 0 ? JSON.stringify(meta) : null;
			if (appendEvent) {
				return appendEvent({
					storyId: input.storyId,
					channel: input.channel,
					kind: input.kind,
					actorId: input.actorId ?? null,
					audienceIds: input.audienceIds,
					body: input.body,
					metaJson,
				});
			}
			const now = String(Date.now());
			return {
				storyId: input.storyId,
				ownerStoryId: input.storyId,
				seq: String(++serial),
				uid: `mock-msg-${serial}`,
				originUid: null,
				atMs: now,
				realAtMs: now,
				channel: input.channel,
				kind: input.kind,
				actorId: input.actorId ?? null,
				actorName: null,
				place: null,
				body: input.body,
				audienceIds: [...input.audienceIds],
				metaJson: metaJson ?? "{}",
				deleted: false,
				purged: false,
				rev: "1",
			};
		},
	};
}
