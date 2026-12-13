import { afterEach, describe, expect, it } from "vitest";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { createSceneStore } from "$/features/scene/sceneStore.svelte";
import { createIpcSceneBackend } from "$/features/scene/ipcBackend";
import { library } from "./library.svelte";

describe("character library story list", () => {
	let mock: MockInvokeController | null = null;
	afterEach(() => {
		mock?.restore();
		mock = null;
	});

	it("drops a deleted story from the character's conversation list", async () => {
		let stories = [
			{ id: "s1", title: "A", pinned: false, persona: "me", people: ["yuna"], preset: null, profile: null },
			{ id: "s2", title: "B", pinned: false, persona: "me", people: ["yuna"], preset: null, profile: null },
		];
		mock = installInvokeMock((cmd, args) => {
			if (cmd === "list_stories") return stories;
			if (cmd === "delete_story") {
				stories = stories.filter((s) => s.id !== args?.story);
				return null;
			}
			return [];
		});
		await library.load();
		expect(library.storiesOfCharacter("yuna").map((s) => s.id)).toEqual(["s1", "s2"]);

		const scene = createSceneStore(() => createIpcSceneBackend());
		await scene.deleteStory("s1");

		await new Promise((r) => setTimeout(r, 0));
		expect(library.storiesOfCharacter("yuna").map((s) => s.id)).toEqual(["s2"]);
	});
});
