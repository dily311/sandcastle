import "$/lib/utils/i18n";
import { tr } from "$/lib/utils/i18n";
import type { ActorRef, SceneBackend, SceneEvent, SendCallbacks, StorySummary, StreamHandle } from "./types";

const $_ = tr;

export interface StubBackendOptions {
	thinkMs?: number;
	chunkMs?: number;
}

function summarizeLine(body: string): string {
	return body.replace(/\s+/g, " ").trim().slice(0, 80);
}

export function createStubSceneBackend(options: StubBackendOptions = {}): SceneBackend {
	const thinkMs = options.thinkMs ?? 350;
	const chunkMs = options.chunkMs ?? 200;

	const now = Date.now();
	const userActor: ActorRef = { id: "user", name: $_("scene.stub.userName") };
	const yuna: ActorRef = { id: "yuna", name: $_("scene.stub.yunaName") };
	const minji: ActorRef = { id: "minji", name: $_("scene.stub.minjiName") };

	const partnerByStory: Record<string, ActorRef> = {
		"story-bookstore": yuna,
		"story-rooftop": minji,
	};

	const msg1 = $_("scene.stub.story1Msg1");
	const msg2 = $_("scene.stub.story1Msg2");
	const msg3 = $_("scene.stub.story1Msg3");
	const story2Msg1 = $_("scene.stub.story2Msg1");

	const eventsByStory = new Map<string, SceneEvent[]>([
		[
			"story-bookstore",
			[
				{ story: "story-bookstore", seq: 1, at: now - 18 * 60_000, actor: yuna, kind: "assistant", body: msg1 },
				{ story: "story-bookstore", seq: 2, at: now - 12 * 60_000, actor: userActor, kind: "user", body: msg2 },
				{ story: "story-bookstore", seq: 3, at: now - 5 * 60_000, actor: yuna, kind: "assistant", body: msg3 },
			],
		],
		[
			"story-rooftop",
			[
				{ story: "story-rooftop", seq: 1, at: now - 3 * 3_600_000, actor: minji, kind: "assistant", body: story2Msg1 },
			],
		],
	]);

	const stories: StorySummary[] = [
		{
			id: "story-bookstore",
			title: $_("scene.stub.story1Title"),
			lastLine: summarizeLine(msg3),
			at: now - 5 * 60_000,
		},
		{
			id: "story-rooftop",
			title: $_("scene.stub.story2Title"),
			lastLine: summarizeLine(story2Msg1),
			at: now - 3 * 3_600_000,
		},
	];

	function updateSummary(storyId: string, body: string, at: number) {
		const target = stories.find((s) => s.id === storyId);
		if (!target) return;
		target.lastLine = summarizeLine(body);
		target.at = at;
	}

	return {
		listStories(): StorySummary[] {
			return stories.map((s) => ({ ...s }));
		},
		loadEvents(storyId: string): SceneEvent[] {
			return (eventsByStory.get(storyId) ?? []).map((e) => ({
				...e,
				actor: e.actor ? { ...e.actor } : null,
			}));
		},
		send(storyId: string, text: string, callbacks: SendCallbacks): StreamHandle {
			const list = eventsByStory.get(storyId) ?? [];
			if (!eventsByStory.has(storyId)) eventsByStory.set(storyId, list);

			const sentAt = Date.now();
			const userEvent: SceneEvent = {
				story: storyId,
				seq: (list.at(-1)?.seq ?? 0) + 1,
				at: sentAt,
				actor: { ...userActor },
				kind: "user",
				body: text,
			};
			list.push(userEvent);
			updateSummary(storyId, text, sentAt);
			callbacks.onUserEvent(userEvent);

			const replyActor = partnerByStory[storyId] ?? yuna;
			callbacks.onStreamStart({ ...replyActor });

			const snippet = summarizeLine(text).slice(0, 40);
			const chunk1 = $_("scene.stub.replyChunk1");
			const chunk2 = $_("scene.stub.replyChunk2", { actor: replyActor.name, snippet });
			const fullReply = `${chunk1}${chunk2}`;

			const timers: ReturnType<typeof setTimeout>[] = [];
			let cancelled = false;

			timers.push(
				setTimeout(() => {
					if (cancelled) return;
					callbacks.onStreamChunk(chunk1);
				}, thinkMs),
			);

			timers.push(
				setTimeout(() => {
					if (cancelled) return;
					callbacks.onStreamChunk(fullReply);
				}, thinkMs + chunkMs),
			);

			timers.push(
				setTimeout(() => {
					if (cancelled) return;
					const doneAt = Date.now();
					const replyEvent: SceneEvent = {
						story: storyId,
						seq: (list.at(-1)?.seq ?? 0) + 1,
						at: doneAt,
						actor: { ...replyActor },
						kind: "assistant",
						body: fullReply,
					};
					list.push(replyEvent);
					updateSummary(storyId, fullReply, doneAt);
					callbacks.onStreamDone(replyEvent);
				}, thinkMs + chunkMs * 2),
			);

			return {
				cancel() {
					cancelled = true;
					for (const t of timers) clearTimeout(t);
					timers.length = 0;
				},
			};
		},
	};
}
