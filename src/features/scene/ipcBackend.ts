import {
	events,
	type Branch_Serialize,
	type Person,
	type SceneEvent_Serialize,
	type StoryInfo_Serialize,
} from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import type {
	ActorRef,
	BranchNode,
	CreateStoryInput,
	GenerationOutcome,
	PromptPreview,
	SceneBackend,
	SceneEvent,
	SceneEventKind,
	SendCallbacks,
	StoryOptions,
	StorySummary,
} from "./types";

function summarizeLine(body: string): string {
	return body.replace(/\s+/g, " ").trim().slice(0, 80);
}

function parseTimestamp(raw: string | null | undefined): number | null {
	if (!raw) return null;
	const ms = Date.parse(raw);
	return Number.isFinite(ms) ? ms : null;
}

function normalizeOutcome(state: string): GenerationOutcome {
	switch (state) {
		case "completed":
		case "cancelled":
		case "failed":
		case "denied":
		case "unknown":
			return state;
		default:
			return "unknown";
	}
}

function parsePromptPreview(raw: string): PromptPreview {
	try {
		const parsed = JSON.parse(raw) as {
			messages?: Array<{ role?: unknown; content?: unknown; token?: unknown }>;
		};
		if (parsed && Array.isArray(parsed.messages)) {
			return {
				messages: parsed.messages.map((m) => ({
					role: typeof m.role === "string" ? m.role : "system",
					content: typeof m.content === "string" ? m.content : "",
					token: typeof m.token === "number" && Number.isFinite(m.token) ? m.token : 0,
				})),
			};
		}
	} catch {
		// fall back to raw text
	}
	return raw.trim() ? { messages: [{ role: "system", content: raw, token: 0 }] } : { messages: [] };
}

export function createIpcSceneBackend(): SceneBackend {
	const peopleById = new Map<string, Person>();
	const storyInfoById = new Map<string, StoryInfo_Serialize>();
	const summaryCache = new Map<string, { lastLine: string; at: number | null }>();
	const activeRequests = new Map<string, SendCallbacks>();

	let listeningPromise: Promise<void> | null = null;
	let unlistenFns: Array<() => void | Promise<void>> = [];

	function updatePeopleCache(people: Person[]) {
		peopleById.clear();
		for (const person of people) {
			peopleById.set(person.id, person);
		}
	}

	function resolveActor(id: string | null | undefined): ActorRef | null {
		if (!id) return null;
		const found = peopleById.get(id);
		return { id, name: found?.name ?? id };
	}

	function mapStory(info: StoryInfo_Serialize): StorySummary {
		storyInfoById.set(info.id, info);
		const cached = summaryCache.get(info.id);
		return {
			id: info.id,
			title: info.title,
			lastLine: cached?.lastLine ?? "",
			at: cached?.at ?? null,
			persona: info.persona ?? null,
			people: [...info.people],
			preset: info.preset ?? null,
			profile: info.profile ?? null,
			personaActor: resolveActor(info.persona),
			castActors: info.people.map((id) => resolveActor(id)!).filter(Boolean),
		};
	}

	function resolveKind(event: SceneEvent_Serialize, storyInfo: StoryInfo_Serialize | undefined): SceneEventKind {
		if (event.kind === "system" || event.kind === "user" || event.kind === "assistant") {
			return event.kind;
		}
		if (!event.actor) return "system";
		if (storyInfo?.persona && event.actor === storyInfo.persona) return "user";
		if (peopleById.get(event.actor)?.kind === "persona") return "user";
		return "assistant";
	}

	function mapEvent(event: SceneEvent_Serialize, storyInfo: StoryInfo_Serialize | undefined): SceneEvent {
		const seqNum = Number(event.seq);
		const candidateCount =
			typeof event.candidateCount === "number" && Number.isFinite(event.candidateCount) && event.candidateCount >= 1
				? Math.floor(event.candidateCount)
				: 1;
		const rawChosen =
			typeof event.chosenIndex === "number" && Number.isFinite(event.chosenIndex)
				? Math.floor(event.chosenIndex)
				: 0;
		const chosenIndex = Math.max(0, Math.min(rawChosen, candidateCount - 1));
		return {
			story: event.story,
			seq: Number.isFinite(seqNum) ? seqNum : 0,
			at: parseTimestamp(event.at) ?? parseTimestamp(event.realAt) ?? Date.now(),
			actor: resolveActor(event.actor),
			kind: resolveKind(event, storyInfo),
			body: event.body,
			candidateCount,
			chosenIndex,
		};
	}

	function mapBranch(raw: Branch_Serialize): BranchNode {
		const forkNum = raw.forkSeq !== null && raw.forkSeq !== undefined ? Number(raw.forkSeq) : null;
		return {
			id: raw.id,
			forkSeq: forkNum !== null && Number.isFinite(forkNum) ? forkNum : null,
			preview: raw.preview ?? null,
			children: Array.isArray(raw.children) ? raw.children.map(mapBranch) : [],
		};
	}

	async function ensureListeners(): Promise<void> {
		if (listeningPromise) return listeningPromise;
		listeningPromise = (async () => {
			const unlistenDelta = await events.generateDelta.listen((e) => {
				const cb = activeRequests.get(e.payload.requestId);
				cb?.onDelta(e.payload.delta);
			});
			const unlistenDone = await events.generateDone.listen((e) => {
				const cb = activeRequests.get(e.payload.requestId);
				if (!cb) return;
				activeRequests.delete(e.payload.requestId);
				cb.onDone(normalizeOutcome(e.payload.state), e.payload.seq ?? null);
			});
			unlistenFns = [unlistenDelta, unlistenDone];
		})().catch((err) => {
			listeningPromise = null;
			throw err;
		});
		return listeningPromise;
	}

	return {
		async listStories(): Promise<StorySummary[]> {
			const [stories, people] = await Promise.all([
				call(commands.listStories()),
				call(commands.listPeople(), { silent: true }).catch(() => null),
			]);
			if (people) updatePeopleCache(people);
			return stories.map(mapStory);
		},

		async createStory(input: CreateStoryInput): Promise<StorySummary> {
			const created = await call(
				commands.createStory(input.title, input.persona, input.people, input.preset, input.profile),
			);
			return mapStory(created);
		},

		async loadStoryOptions(): Promise<StoryOptions> {
			const [people, presets, profiles] = await Promise.all([
				call(commands.listPeople()),
				call(commands.listLibrary("preset")),
				call(commands.listProfiles()),
			]);
			updatePeopleCache(people);
			return {
				personas: people
					.filter((p) => p.kind === "persona")
					.map((p) => ({ id: p.id, name: p.name })),
				cast: people
					.filter((p) => p.kind !== "persona")
					.map((p) => ({ id: p.id, name: p.name })),
				presets: presets
					.filter((item) => item.kind === "preset")
					.map((item) => ({ id: item.id, name: item.name })),
				profiles: profiles.map((p) => ({
					id: p.id,
					name: p.name,
					model: p.model,
					isDefault: p.isDefault,
				})),
			};
		},

		async loadEvents(storyId: string): Promise<SceneEvent[]> {
			if (peopleById.size === 0) {
				const people = await call(commands.listPeople(), { silent: true }).catch(() => null);
				if (people) updatePeopleCache(people);
			}
			const raw = await call(commands.listScene(storyId));
			const info = storyInfoById.get(storyId);
			const mapped = raw
				.filter((e) => !e.deleted && (!e.channel || e.channel === "scene"))
				.map((e) => mapEvent(e, info));
			const last = mapped.at(-1);
			if (last) {
				summaryCache.set(storyId, { lastLine: summarizeLine(last.body), at: last.at });
			}
			return mapped;
		},

		async send(storyId: string, text: string, requestId: string, callbacks: SendCallbacks): Promise<void> {
			activeRequests.set(requestId, callbacks);
			try {
				await ensureListeners();
				await call(commands.send(storyId, text, requestId));
			} catch (err) {
				activeRequests.delete(requestId);
				throw err;
			}
		},

		async regenerate(storyId: string, seq: number, requestId: string, callbacks: SendCallbacks): Promise<void> {
			activeRequests.set(requestId, callbacks);
			try {
				await ensureListeners();
				await call(commands.regenerate(storyId, String(seq), requestId));
			} catch (err) {
				activeRequests.delete(requestId);
				throw err;
			}
		},

		async continueLast(storyId: string, seq: number, requestId: string, callbacks: SendCallbacks): Promise<void> {
			activeRequests.set(requestId, callbacks);
			try {
				await ensureListeners();
				await call(commands.continueLast(storyId, String(seq), requestId));
			} catch (err) {
				activeRequests.delete(requestId);
				throw err;
			}
		},

		async chooseCandidate(storyId: string, seq: number, index: number): Promise<void> {
			await call(commands.chooseCandidate(storyId, String(seq), index));
		},

		async forkAt(storyId: string, seq: number): Promise<string> {
			return await call(commands.forkAt(storyId, String(seq)));
		},

		async listBranches(storyId: string): Promise<BranchNode> {
			const raw = await call(commands.listBranches(storyId));
			return mapBranch(raw);
		},

		async cancel(requestId: string): Promise<boolean> {
			return await call(commands.cancel(requestId));
		},

		async previewPrompt(storyId: string): Promise<PromptPreview> {
			const raw = await call(commands.previewPrompt(storyId));
			return parsePromptPreview(raw);
		},

		dispose() {
			activeRequests.clear();
			const fns = unlistenFns;
			unlistenFns = [];
			listeningPromise = null;
			for (const fn of fns) {
				try {
					const res = fn();
					if (res && typeof (res as Promise<unknown>).catch === "function") {
						void (res as Promise<unknown>).catch(() => {});
					}
				} catch {
					// ignore cleanup errors
				}
			}
		},
	};
}
