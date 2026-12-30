import { t } from "$/i18n/index.svelte";
import { bgmConfigOf } from "./music";
import { creditsOf } from "./music.svelte";
import type { AppState } from "./state.svelte";

/** What the player shows of the music, wherever it stands. */
export function createMusicFace(app: AppState, storyId: () => string | undefined) {
	const { music } = app;
	const current = $derived(music.current);
	/** The person has to do something before it plays. */
	const asks = $derived(music.statusKind === "blocked_autoplay" || music.statusKind === "yt_consent_required" || music.statusKind === "browser_external_only");
	const failed = $derived(music.statusKind === "file_missing" || music.statusKind === "unsupported_codec" || music.statusKind === "io_error" || music.statusKind === "yt_error");
	const label = $derived(asks ? t("music.playerAsks") : failed ? t("music.playerFailed") : current ? t("music.playerOf", { title: current.title }) : t("music.player"));
	const subtitle = $derived.by(() => {
		if (!current) return storyId() && music.activeStoryCue ? music.activeStoryCue : "";
		const credits = creditsOf(current);
		if (credits) return credits;
		if (asks) return t(music.statusKind === "yt_consent_required" ? "music.allowYoutube" : music.statusKind === "browser_external_only" ? "music.openExternal" : "music.play");
		if (failed) return t(music.statusKind === "file_missing" ? "music.unavailable" : "music.retry");
		if (current.source.kind === "youtube") return t("music.source.youtube");
		return "";
	});
	const story = $derived(app.story(storyId() ?? ""));
	return {
		/** There is music, or the open story may have some. */
		get shown() {
			return !app.notify?.disguiseMode && (current !== null || music.statusKind !== "idle" || (!!story && bgmConfigOf(story).enabled));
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
			return music.playing || music.buffering;
		},
	};
}
