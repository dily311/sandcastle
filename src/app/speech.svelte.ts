import type { commands as Commands } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";

/** Where words were said, and what the caller last saw of who may see what. */
export interface SpeechPlace {
	storyId: string | null;
	channel: string | null;
	expectedVisibilityEpoch?: string | null;
	expectedRestoreGeneration?: string | null;
}
interface Visibility {
	/** Goes up whenever who may see what changes. */
	epoch: () => number;
	fence: () => { expectedVisibilityEpoch: string | null; expectedRestoreGeneration: string | null };
}
const NOWHERE: Visibility = { epoch: () => 0, fence: () => ({ expectedVisibilityEpoch: null, expectedRestoreGeneration: null }) };

/** Playback belongs to an entry. Sound belongs to its text and voice, and to the room it was said in for those who were there. */
export function createSpeech(commands: typeof Commands, voiceKey: (personId: string | null) => unknown = () => null, visibility: Visibility = NOWHERE) {
	let speaking = $state<string | null>(null);
	/** Sound is coming out now, not while it is being fetched or made ready. */
	let audible = $state(false);
	let audio: HTMLAudioElement | null = null;
	let url: string | null = null;
	let turn = 0;
	const pending = new Map<string, Promise<Blob>>();
	const recent = new Map<string, Blob>();

	function stop() {
		turn++;
		if (audio) {
			audio.onended = audio.onerror = audio.onplaying = audio.onpause = null;
			audio.pause();
			audio = null;
		}
		if (url) URL.revokeObjectURL(url);
		url = null;
		speaking = null;
		audible = false;
	}

	async function sound(text: string, personId: string | null, place: SpeechPlace) {
		const epoch = visibility.epoch();
		const id = JSON.stringify([epoch, place.storyId, place.channel, personId, voiceKey(personId), text]);
		const known = recent.get(id) ?? pending.get(id);
		if (known) return known;
		const request = commands.speechV1({ text, personId, storyId: place.storyId, channel: place.channel, ...visibility.fence() }).then(({ mimeType, dataBase64 }) =>
			new Blob([Uint8Array.from(atob(dataBase64), c => c.charCodeAt(0))], { type: mimeType }),
		);
		pending.set(id, request);
		try {
			const blob = await request;
			// Older sounds are cached on disk by the engine.
			if (recent.size >= 16) recent.delete(recent.keys().next().value!);
			if (epoch === visibility.epoch()) recent.set(id, blob);
			return blob;
		} finally {
			pending.delete(id);
		}
	}

	return {
		get speaking() {
			return speaking;
		},
		get audible() {
			return audible;
		},
		stop,
		/** Who may see what changed: nothing said before is played or kept. */
		forget() {
			stop();
			recent.clear();
			pending.clear();
		},
		async say(key: string, text: string, personId: string | null, place: SpeechPlace = { storyId: null, channel: null }) {
			stop();
			const current = turn;
			const epoch = visibility.epoch();
			speaking = key;
			try {
				const blob = await sound(text, personId, place);
				if (turn !== current) return;
				if (epoch !== visibility.epoch()) return stop();
				url = URL.createObjectURL(blob);
				const own = (audio = new Audio(url));
				own.onended = own.onerror = stop;
				own.onplaying = () => void (audible = audio === own);
				own.onpause = () => void (audio === own && (audible = false));
				if (epoch !== visibility.epoch()) return stop();
				await own.play();
				if (turn === current && audio === own) audible = true;
			} catch (error) {
				if (turn !== current) return;
				stop();
				if (epoch === visibility.epoch()) showError(t("error.speech"), error);
			}
		},
	};
}
