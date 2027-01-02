import { afterEach, expect, it, vi } from "vitest";
import { createLater, type Later } from "./later.svelte";
import type { AppState } from "./state.svelte";

afterEach(() => { vi.useRealTimers(); });

function scheduled(remote: boolean) {
	vi.useFakeTimers();
	const one: Later = {
		id: "draft", story: "story", personaId: "me", ownerDeviceId: "host",
		to: ["friend"], body: "hi", channel: "dm", attachments: [], at: 0, reply: true,
	};
	const sendScheduledReplyV1 = vi.fn(async () => null);
	const story = { id: one.story, personaId: one.personaId, metaJson: JSON.stringify({ later: [one] }) };
	const app = {
		transport: { remote }, commands: { sendScheduledReplyV1 }, deviceId: "host",
		everyStory: [story], story: () => story, tasks: { resync: vi.fn() },
		generationRequest: () => ({ profileId: "profile", modelOverride: "model" }),
		sealed: () => ({ expectedVisibilityEpoch: "5", expectedRestoreGeneration: "2" }),
		reread: async () => { story.metaJson = "{}"; }, touch: vi.fn(),
	};
	const later = createLater(() => app as unknown as AppState);
	return { later, one, sendScheduledReplyV1 };
}

it("only the host polls scheduled drafts", async () => {
	const { later, sendScheduledReplyV1 } = scheduled(false);
	await vi.advanceTimersByTimeAsync(46_000);
	expect(sendScheduledReplyV1).toHaveBeenCalledTimes(1);
	later.destroy();
});

it("remote manual delivery references the stored draft and current fence", async () => {
	const { later, one, sendScheduledReplyV1 } = scheduled(true);
	await vi.advanceTimersByTimeAsync(46_000);
	await later.look();
	expect(sendScheduledReplyV1).not.toHaveBeenCalled();
	await Promise.all([later.send(one), later.send(one)]);
	expect(sendScheduledReplyV1.mock.calls).toEqual([[{
		storyId: "story", draftId: "draft", profileId: "profile", modelOverride: "model",
		expectedVisibilityEpoch: "5", expectedRestoreGeneration: "2",
	}]]);
	later.destroy();
});
