import {
	events,
	type Bookmark_Serialize,
	type Branch_Serialize,
	type Person,
	type SceneEvent_Serialize,
	type StoryInfo_Serialize,
} from "$/ipc/bindings";
import { invokeGetPresence, invokeSetPresence } from "$/features/cast/cast.svelte";
import { tr } from "$/lib/utils/i18n";
import { call, commands } from "$shared/ipc/client";
import type {
	ActorRef,
	AddedSceneImage,
	BranchNode,
	CreateStoryInput,
	GenerationOutcome,
	PromptPreview,
	SceneBackend,
	SceneBookmark,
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
			messages?: Array<{
				role?: unknown;
				content?: unknown;
				token?: unknown;
				source?: { kind?: unknown; name?: unknown } | null;
			}>;
		};
		if (parsed && Array.isArray(parsed.messages)) {
			return {
				messages: parsed.messages.map((m) => ({
					role: typeof m.role === "string" ? m.role : "system",
					content: typeof m.content === "string" ? m.content : "",
					token: typeof m.token === "number" && Number.isFinite(m.token) ? m.token : 0,
					source:
						m.source && typeof m.source === "object" && typeof m.source.kind === "string"
							? { kind: m.source.kind, name: typeof m.source.name === "string" ? m.source.name : null }
							: null,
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
	const imagePathCache = new Map<string, string>();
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
			pinned: Boolean(info.pinned),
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
		if (
			event.kind === "image" ||
			event.kind === "system" ||
			event.kind === "user" ||
			event.kind === "assistant"
		) {
			return event.kind;
		}
		if (!event.actor) return "system";
		if (storyInfo?.persona && event.actor === storyInfo.persona) return "user";
		if (peopleById.get(event.actor)?.kind === "persona") return "user";
		return "assistant";
	}

	function readImageMime(meta: unknown): string | null {
		if (!meta || typeof meta !== "object") return null;
		const mime = (meta as Record<string, unknown>).mime;
		return typeof mime === "string" && mime ? mime : null;
	}

	function readCandidates(meta: unknown): string[] | undefined {
		if (!meta || typeof meta !== "object") return undefined;
		const raw = (meta as Record<string, unknown>).candidates;
		if (!Array.isArray(raw)) return undefined;
		const list = raw.filter((item): item is string => typeof item === "string");
		return list.length ? list : undefined;
	}

	function readModel(meta: unknown): string | null {
		if (!meta || typeof meta !== "object") return null;
		const rec = meta as Record<string, unknown>;
		const info = rec.info && typeof rec.info === "object" ? (rec.info as Record<string, unknown>) : null;
		const m = info?.model ?? rec.model;
		return typeof m === "string" && m.trim() ? m.trim() : null;
	}

	function readOutputTokens(meta: unknown): number | null {
		if (!meta || typeof meta !== "object") return null;
		const rec = meta as Record<string, unknown>;
		const info = rec.info && typeof rec.info === "object" ? (rec.info as Record<string, unknown>) : null;
		const raw = info?.outputTokens ?? info?.tokens ?? rec.outputTokens ?? rec.tokens;
		return typeof raw === "number" && Number.isFinite(raw) && raw > 0 ? Math.floor(raw) : null;
	}

	function mapEvent(event: SceneEvent_Serialize, storyInfo: StoryInfo_Serialize | undefined): SceneEvent {
		const seqNum = Number(event.seq);
		const candidates = readCandidates(event.meta);
		const model = readModel(event.meta);
		const outputTokens = readOutputTokens(event.meta);
		const candidateCount =
			typeof event.candidateCount === "number" && Number.isFinite(event.candidateCount) && event.candidateCount >= 1
				? Math.floor(event.candidateCount)
				: (candidates?.length ?? 1);
		const rawChosen =
			typeof event.chosenIndex === "number" && Number.isFinite(event.chosenIndex)
				? Math.floor(event.chosenIndex)
				: 0;
		const chosenIndex = Math.max(0, Math.min(rawChosen, candidateCount - 1));
		const kind = resolveKind(event, storyInfo);
		const hidden =
			Boolean(event.hidden) ||
			Boolean(event.meta && typeof event.meta === "object" && (event.meta as Record<string, unknown>).hidden === true);
		return {
			story: event.story,
			seq: Number.isFinite(seqNum) ? seqNum : 0,
			at: parseTimestamp(event.at) ?? parseTimestamp(event.realAt) ?? Date.now(),
			actor: resolveActor(event.actor),
			kind,
			body: event.body,
			hidden,
			candidateCount,
			chosenIndex,
			...(candidates ? { candidates } : {}),
			...(model ? { model } : {}),
			...(outputTokens !== null ? { outputTokens } : {}),
			...(kind === "image" ? { imageMime: readImageMime(event.meta) } : {}),
		};
	}

	function mapBookmark(raw: Bookmark_Serialize): SceneBookmark {
		const seqNum = Number(raw.seq);
		return {
			story: raw.story,
			seq: Number.isFinite(seqNum) ? seqNum : 0,
			note: raw.note ?? null,
		};
	}

	async function mapEventsWithImages(
		storyId: string,
		raw: Parameters<typeof mapEvent>[0][],
		updateSummary: boolean,
	): Promise<SceneEvent[]> {
		const info = storyInfoById.get(storyId);
		const mapped = raw
			.filter((e) => !e.deleted && (!e.channel || e.channel === "scene"))
			.map((e) => mapEvent(e, info));
		const withImages = mapped.some((e) => e.kind === "image")
			? await Promise.all(
					mapped.map(async (event) => {
						if (event.kind !== "image") return event;
						const cacheKey = `${storyId}:${event.seq}`;
						const cached = imagePathCache.get(cacheKey);
						if (cached) return { ...event, imagePath: cached };
						try {
							const resolved = await call(commands.imagePath(storyId, String(event.seq)), { silent: true });
							imagePathCache.set(cacheKey, resolved);
							return { ...event, imagePath: resolved };
						} catch {
							return { ...event, imagePath: null };
						}
					}),
				)
			: mapped;
		if (updateSummary) {
			const last = withImages.at(-1);
			if (last) {
				const line = last.kind === "image" ? tr("scene.illust.summary") : summarizeLine(last.body);
				summaryCache.set(storyId, { lastLine: line, at: last.at });
			}
		}
		return withImages;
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
			return mapEventsWithImages(storyId, raw, true);
		},

		async loadPage(storyId: string, before: number | null, limit: number) {
			if (peopleById.size === 0) {
				const people = await call(commands.listPeople(), { silent: true }).catch(() => null);
				if (people) updatePeopleCache(people);
			}
			const page = await call(commands.loadStoryPage(storyId, "scene", before !== null ? String(before) : null, limit));
			const events = await mapEventsWithImages(storyId, page.events, before === null);
			const nextNum = page.nextBefore !== null && page.nextBefore !== undefined ? Number(page.nextBefore) : null;
			return {
				events,
				nextBefore: nextNum !== null && Number.isFinite(nextNum) ? nextNum : null,
			};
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

		async swipeGenerate(storyId: string, seq: number, requestId: string, callbacks: SendCallbacks): Promise<void> {
			activeRequests.set(requestId, callbacks);
			try {
				await ensureListeners();
				await call(commands.swipeGenerate(storyId, String(seq), requestId));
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

		async editMessage(storyId: string, seq: number, content: string): Promise<void> {
			await call(commands.editMessage(storyId, String(seq), content));
		},

		async deleteMessage(storyId: string, seq: number): Promise<void> {
			await call(commands.deleteMessage(storyId, String(seq)));
		},

		async setMessageHidden(storyId: string, seq: number, hidden: boolean): Promise<void> {
			await call(commands.setMessageHidden(storyId, String(seq), hidden));
		},

		async renameStory(storyId: string, title: string): Promise<void> {
			await call(commands.renameStory(storyId, title));
		},

		async pinStory(storyId: string, pinned: boolean): Promise<void> {
			await call(commands.pinStory(storyId, pinned));
		},

		async deleteStory(storyId: string): Promise<void> {
			await call(commands.deleteStory(storyId));
			storyInfoById.delete(storyId);
			summaryCache.delete(storyId);
		},

		async forkAt(storyId: string, seq: number): Promise<string> {
			return await call(commands.forkAt(storyId, String(seq)));
		},

		async listBranches(storyId: string): Promise<BranchNode> {
			const raw = await call(commands.listBranches(storyId));
			return mapBranch(raw);
		},

		async addImage(
			storyId: string,
			afterSeq: number | null,
			fileName: string,
			bytes: number[],
		): Promise<AddedSceneImage> {
			const added = await call(
				commands.addImage(storyId, afterSeq === null ? null : String(afterSeq), fileName, bytes),
			);
			const seqNum = Number(added.seq);
			const seq = Number.isFinite(seqNum) ? seqNum : 0;
			imagePathCache.set(`${storyId}:${seq}`, added.path);
			return { seq, path: added.path, mime: added.mime };
		},

		async imagePath(storyId: string, seq: number): Promise<string> {
			const cacheKey = `${storyId}:${seq}`;
			const cached = imagePathCache.get(cacheKey);
			if (cached) return cached;
			const resolved = await call(commands.imagePath(storyId, String(seq)));
			imagePathCache.set(cacheKey, resolved);
			return resolved;
		},

		async listBookmarks(storyId: string): Promise<SceneBookmark[]> {
			const raw = await call(commands.listBookmarks(storyId), { silent: true });
			return raw.map(mapBookmark);
		},

		async addBookmark(storyId: string, seq: number, note: string | null): Promise<void> {
			await call(commands.addBookmark(storyId, String(seq), note));
		},

		async removeBookmark(storyId: string, seq: number): Promise<void> {
			await call(commands.removeBookmark(storyId, String(seq)));
		},

		async cancel(requestId: string): Promise<boolean> {
			return await call(commands.cancel(requestId));
		},

		async previewPrompt(storyId: string): Promise<PromptPreview> {
			const raw = await call(commands.previewPrompt(storyId));
			return parsePromptPreview(raw);
		},

		async getPresence(storyId: string): Promise<string[]> {
			const ids = await call(invokeGetPresence(storyId), { source: "scene", silent: true });
			return Array.isArray(ids) ? ids.map(String) : [];
		},

		async setPresence(storyId: string, people: string[]): Promise<void> {
			await call(invokeSetPresence(storyId, people), { source: "scene" });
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
