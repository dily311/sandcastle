import { it, expect, vi } from "vitest";
import { musicChannel } from "./musicChannel";

it("binds postMessage to the current player frame, origin, token and generation", () => {
	const frame = document.createElement("iframe");
	document.body.append(frame);
	const source = frame.contentWindow!;
	const post = vi.spyOn(source, "postMessage").mockImplementation(() => {});
	const accept = vi.fn();
	const origin = "http://127.0.0.1:4567";
	const token = "a".repeat(64);
	const channel = musicChannel(frame, origin + "/p/" + "b".repeat(64) + "#" + token, accept);
	const open = { cmd: "open", videoId: "12345678901", volume: 40, startSeconds: 0, muted: false, autoplay: true, loopTrack: false } as const;
	channel.send(3, open);
	channel.send(2, open);
	channel.send(2, { cmd: "stop" });
	expect(post).toHaveBeenCalledExactlyOnceWith({ ...open, token, playGen: 3 }, origin);
	const data = { token, playGen: 3, ready: true, state: 1, duration: 60, currentTime: 5, errorCode: null, autoplayBlocked: false };
	const emit = (patch: MessageEventInit) => window.dispatchEvent(new MessageEvent("message", { origin, source, data, ...patch }));
	emit({ origin: "http://localhost:4567" });
	emit({ source: window });
	for (const patch of [{ playGen: 2 }, { token: "x" }, { state: 4 }, { currentTime: NaN }, { cmd: "play" }]) emit({ data: { ...data, ...patch } });
	expect(accept).not.toHaveBeenCalled();
	emit({});
	expect(accept).toHaveBeenCalledOnce();
	channel.dispose();
	emit({});
	expect(accept).toHaveBeenCalledOnce();
});
