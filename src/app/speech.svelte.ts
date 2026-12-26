import type { commands as Commands } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";

/** Playback belongs to an entry. Sound belongs to its text and voice. */
export function createSpeech(commands: typeof Commands, voiceKey: (personId: string | null) => unknown = () => null) {
	let speaking = $state<string | null>(null);
	let audio: HTMLAudioElement | null = null;
	let url: string | null = null;
	let turn = 0;
	const pending = new Map<string, Promise<Blob>>();
	const recent = new Map<string, Blob>();

	function stop() {
		turn++;
		if (audio) {
			audio.onended = audio.onerror = null;
			audio.pause();
			audio = null;
		}
		if (url) URL.revokeObjectURL(url);
		url = null;
		speaking = null;
	}

	async function sound(text: string, personId: string | null) {
		const id = JSON.stringify([text, personId, voiceKey(personId)]);
		const known = recent.get(id) ?? pending.get(id);
		if (known) return known;
		const request = commands.speechV1({ text, personId }).then(({ mimeType, dataBase64 }) =>
			new Blob([Uint8Array.from(atob(dataBase64), c => c.charCodeAt(0))], { type: mimeType }),
		);
		pending.set(id, request);
		try {
			const blob = await request;
			// Older sounds are cached on disk by the engine.
			if (recent.size >= 16) recent.delete(recent.keys().next().value!);
			recent.set(id, blob);
			return blob;
		} finally {
			pending.delete(id);
		}
	}

	return {
		get speaking() {
			return speaking;
		},
		stop,
		async say(key: string, text: string, personId: string | null) {
			stop();
			const current = turn;
			speaking = key;
			try {
				const blob = await sound(text, personId);
				if (turn !== current) return;
				url = URL.createObjectURL(blob);
				audio = new Audio(url);
				audio.onended = audio.onerror = stop;
				await audio.play();
			} catch (error) {
				if (turn !== current) return;
				stop();
				showError(t("error.speech"), error);
			}
		},
	};
}
