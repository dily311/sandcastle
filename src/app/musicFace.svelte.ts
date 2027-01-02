import { t } from "$/i18n/index.svelte";
import { bgmConfigOf } from "./music";
import { creditsOf } from "./music.svelte";
import type { AppState } from "./state.svelte";

/** What the player shows of the music, wherever it stands. */
export function createMusicFace(app: AppState, storyId: () => string | undefined) {
	const { music } = app;
	const current = $derived(music.manualCurrent);
	/** The person has to do something before it plays. */
	const asks = $derived(music.manualStatusKind === "blocked_autoplay" || music.manualStatusKind === "yt_consent_required" || music.manualStatusKind === "browser_external_only");
	const failed = $derived(music.manualStatusKind === "file_missing" || music.manualStatusKind === "unsupported_codec" || music.manualStatusKind === "io_error" || music.manualStatusKind === "yt_error");
	const label = $derived(asks ? t("music.playerAsks") : failed ? t("music.playerFailed") : current ? t("music.playerOf", { title: current.title }) : t("music.player"));
	const subtitle = $derived.by(() => {
		if (!current) return "";
		const credits = creditsOf(current);
		if (credits) return credits;
		if (asks) return t(music.manualStatusKind === "yt_consent_required" ? "music.allowYoutube" : music.manualStatusKind === "browser_external_only" ? "music.openExternal" : "music.play");
		if (failed) return t(music.manualStatusKind === "file_missing" ? "music.unavailable" : "music.retry");
		return "";
	});
	const story = $derived(app.story(storyId() ?? ""));
	return {
		/** There is music, or the open story may have some. */
		get shown() {
			return !app.notify?.disguiseMode && (current !== null || music.manualQueue.length > 0 || music.manualStatusKind !== "idle" || (!!story && bgmConfigOf(story).enabled));
		},
		get current() {
			return current;
		},
		get waits() {
			return asks || failed;
		},
		get label() {
			return label;
		},
		get title() {
			return current?.title ?? t("music.player");
		},
		get subtitle() {
			return subtitle;
		},
		get playing() {
			return music.manualPlaying;
		},
	};
}
