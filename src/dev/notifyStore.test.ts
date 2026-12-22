import { describe, expect, it } from "vitest";
import { createMockTransport } from "$/lib/ipc/transport";
import { createNotifyStore } from "./notifyStore.svelte";

describe("Notify store & Disguise Mode mock", () => {
	it("loads default settings and saves updates", async () => {
		const transport = createMockTransport();
		const notify = createNotifyStore(transport);

		const initial = await notify.loadSettings();
		expect(initial?.enabled).toBe(true);
		expect(initial?.disguiseMode).toBe(false);
		expect(initial?.soundMode).toBe("default");
		expect(initial?.language).toBe("ko");

		const saved = await notify.saveSettings({
			enabled: true,
			disguiseMode: true,
			disguiseTitle: "System Notice",
			disguiseBody: "Background sync finished",
			disguiseIconPath: "C:/icons/neutral.png",
			soundMode: "mute",
			language: "en",
			kinds: {
				reply: true,
				proactive: false,
				task: true,
				failure: true,
				sync: false,
			},
			quietHours: {
				enabled: true,
				start: "22:30",
				end: "06:30",
			},
		});

		expect(saved?.disguiseMode).toBe(true);
		expect(saved?.disguiseTitle).toBe("System Notice");
		expect(saved?.disguiseBody).toBe("Background sync finished");
		expect(saved?.disguiseIconPath).toBe("C:/icons/neutral.png");
		expect(saved?.soundMode).toBe("mute");
		expect(saved?.language).toBe("en");
		expect(saved?.kinds.proactive).toBe(false);
		expect(saved?.quietHours.enabled).toBe(true);
	});

	it("checks permission status and updates focus cleanly", async () => {
		const transport = createMockTransport();
		const notify = createNotifyStore(transport);

		const perm = await notify.requestPermission();
		expect(perm).toEqual({ granted: true, platform: "mock" });
		expect(notify.permission?.granted).toBe(true);

		await notify.setFocus({ visible: false, storyId: "story-root", channel: null });
		expect(notify.error).toBe("");
	});

	it("renders normal vs disguised test previews accurately", async () => {
		const transport = createMockTransport();
		const notify = createNotifyStore(transport);

		await notify.loadSettings();

		const normal = await notify.sendTest({
			characterName: "Yuna",
			sampleMessage: "Hello there!",
			characterAvatarPath: "C:/avatars/yuna.png",
			disguiseModeOverride: false,
		});
		expect(normal).toEqual({
			title: "Yuna",
			body: "Hello there!",
			disguised: false,
			circleIcon: true,
			iconPath: "C:/avatars/yuna.png",
			silent: false,
			dispatched: true,
			platform: "mock",
		});

		const disguisedDefault = await notify.sendTest({
			characterName: "Yuna",
			sampleMessage: "Secret RP line",
			characterAvatarPath: "C:/avatars/yuna.png",
			disguiseModeOverride: true,
		});
		expect(disguisedDefault?.disguised).toBe(true);
		expect(disguisedDefault?.circleIcon).toBe(false);
		expect(disguisedDefault?.title).not.toContain("Yuna");
		expect(disguisedDefault?.body).not.toContain("Secret RP line");
		expect(disguisedDefault?.iconPath).toBeNull();

		await notify.saveSettings({
			disguiseMode: true,
			disguiseTitle: "Calendar",
			disguiseBody: "Reminder updated",
			soundMode: "mute",
		});
		const disguisedCustom = await notify.sendTest({
			characterName: "Yuna",
			sampleMessage: "Secret RP line",
			disguiseModeOverride: null,
		});
		expect(disguisedCustom).toEqual({
			title: "Calendar",
			body: "Reminder updated",
			disguised: true,
			circleIcon: false,
			iconPath: null,
			silent: true,
			dispatched: true,
			platform: "mock",
		});
	});
});
