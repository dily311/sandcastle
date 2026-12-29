import type { MusicYtStateEventV1 } from "../bindings";

type PlayerCommand =
	| { cmd: "open"; videoId: string; startSeconds: number; volume: number; muted: boolean; autoplay: boolean; loopTrack: boolean }
	| { cmd: "play" | "pause" | "stop" | "close" }
	| { cmd: "seek" | "volume"; value: number }
	| { cmd: "mute"; value: boolean };

/** Parent half of the loopback protocol. One channel belongs to one mounted iframe. */
export function musicChannel(frame: HTMLIFrameElement, bridgeUrl: string, onState: (state: MusicYtStateEventV1) => void) {
	const url = new URL(bridgeUrl);
	const token = url.hash.slice(1);
	if (url.protocol !== "http:" || url.hostname !== "127.0.0.1" || !url.port || url.username || url.password ||
		url.search || !/^\/p\/[a-f0-9]{64}$/.test(url.pathname) || !/^[a-f0-9]{64}$/.test(token)) throw new Error("Invalid music bridge");
	let activePlayGen = -1;
	const receive = (event: MessageEvent) => {
		const data = event.data;
		if (!frame.contentWindow || event.origin !== url.origin || event.source !== frame.contentWindow ||
			!data || data.token !== token || activePlayGen < 0 || data.playGen !== activePlayGen) return;
		const { playGen, ready, state, currentTime, duration, errorCode, autoplayBlocked } = data;
		if (Object.keys(data).length !== 8 || typeof ready !== "boolean" || ![-1, 0, 1, 2, 3, 5].includes(state) ||
			!Number.isFinite(currentTime) || currentTime < 0 || !Number.isFinite(duration) || duration < 0 ||
			(errorCode !== null && !Number.isSafeInteger(errorCode)) || typeof autoplayBlocked !== "boolean") return;
		onState({ playGen, ready, state, currentTime, duration, errorCode, autoplayBlocked });
	};
	window.addEventListener("message", receive);
	return {
		send(playGen: number, command: PlayerCommand) {
			if (!Number.isSafeInteger(playGen) || playGen < 0 || playGen > 0xffffffff) return;
			if (command.cmd === "open" && playGen > activePlayGen) activePlayGen = playGen;
			else if (command.cmd === "open" || playGen !== activePlayGen) return;
			frame.contentWindow?.postMessage({ ...command, token, playGen }, url.origin);
		},
		dispose() {
			window.removeEventListener("message", receive);
			frame.remove();
		},
	};
}
