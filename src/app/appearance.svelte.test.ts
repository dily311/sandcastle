import { flushSync } from "svelte";
import { expect, it } from "vitest";
import { appearanceReady, applyAppearance, setOwnThemes, wearForStory } from "./appearance.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";

it("settles story theme switches without re-running the route effect from paint", async () => {
	const settings = await createMockTransport().commands.appSettingsGetV1();
	const appearance = { ...settings, colorMode: "light" as const, messages: settings.messageLook.style, names: settings.messageLook.names, speech: settings.messageLook.speech };
	setOwnThemes([{ id: "story-theme", name: "Story theme", dataJson: JSON.stringify({ light: {}, dark: {}, appearance: { textSize: 130 } }) }]);
	applyAppearance(appearance);
	let selected = $state<string | null>(null);
	let runs = 0;
	const stop = $effect.root(() => {
		$effect(() => {
			expect(++runs).toBeLessThan(4);
			wearForStory(selected);
			return () => wearForStory(null);
		});
	});
	try {
		flushSync();
		flushSync(() => { selected = "story-theme"; });
		await appearanceReady();
		expect(document.documentElement.dataset.theme).toBe("story-theme");
		expect(document.documentElement.style.getPropertyValue("--text-story")).toContain("* 1.3");
		flushSync(() => { selected = null; });
		await appearanceReady();
		expect(document.documentElement.dataset.theme).toBe(settings.theme);
	} finally {
		stop();
		setOwnThemes([]);
	}
});
