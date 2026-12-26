import { afterEach, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/transport";
import { createSpeech } from "./speech.svelte";

afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

function setup(voice?: () => string) {
	const { commands } = createMockTransport();
	const say = vi.spyOn(commands, "speechV1").mockResolvedValue({ mimeType: "audio/mp3", dataBase64: "QQ==" });
	const played = vi.fn();
	const release = vi.fn();
	vi.stubGlobal("URL", class extends URL {
		static createObjectURL = () => crypto.randomUUID();
		static revokeObjectURL = release;
	});
	vi.stubGlobal("Audio", class {
		play = played;
		pause = vi.fn();
	});
	return { speech: createSpeech(commands, voice), say, played, release };
}

it("같은 사건 번호라도 다른 화자와 번역문을 구별한다", async () => {
	const { speech, say, release } = setup();
	await speech.say("1:1", "A", "a");
	await speech.say("1:1", "B", "b");
	await speech.say("1:1", "번역", "b");
	speech.stop();
	expect(say.mock.calls.map(([v]) => v.text)).toEqual(["A", "B", "번역"]);
	expect(release).toHaveBeenCalledTimes(3);
});

it("이미 만든 음성은 다시 쓰되 목소리가 바뀌면 새로 요청한다", async () => {
	let voice = "first";
	const { speech, say } = setup(() => voice);
	await speech.say("s:1:1", "A", "a");
	await speech.say("s:1:1", "A", "a");
	expect(say).toHaveBeenCalledTimes(1);
	voice = "second";
	await speech.say("s:1:1", "A", "a");
	expect(say).toHaveBeenCalledTimes(2);
	speech.stop();
});

it("같은 음성을 다시 눌러도 한 번만 요청하고 마지막 재생만 시작한다", async () => {
	const { speech, say, played } = setup();
	const first = speech.say("1:1", "A", "a");
	speech.stop();
	await Promise.all([first, speech.say("1:1", "A", "a")]);
	expect(say).toHaveBeenCalledTimes(1);
	expect(played).toHaveBeenCalledTimes(1);
});
