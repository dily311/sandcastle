import type { commands as Commands } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";

/** Reads one thing out loud at a time. */
export function createSpeech(commands: typeof Commands) {
	let speaking = $state<string | null>(null);
	let audio: HTMLAudioElement | null = null;
	/** What was made once is not paid for again while the app is open. */
	const made = new Map<string, string>();
	function stop() {
		audio?.pause();
		audio = null;
		speaking = null;
	}
	return {
		get speaking() {
			return speaking;
		},
		stop,
		async say(key: string, text: string, personId: string | null) {
			stop();
			speaking = key;
			try {
				let url = made.get(key);
				if (!url) {
					const { mimeType, dataBase64 } = await commands.speechV1({ text, personId });
					url = URL.createObjectURL(new Blob([Uint8Array.from(atob(dataBase64), c => c.charCodeAt(0))], { type: mimeType }));
					made.set(key, url);
				}
				if (speaking !== key) return;
				audio = new Audio(url);
				audio.onended = stop;
				await audio.play();
			} catch (error) {
				if (speaking === key) stop();
				showError(t("error.speech"), error);
			}
		},
	};
}
