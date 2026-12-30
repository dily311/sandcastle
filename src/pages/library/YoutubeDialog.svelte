<script lang="ts">
	import { DEFAULT_MUSIC, formatDuration, parseYoutubeUrl } from "$/app/music";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import TextField from "$/ui/TextField.svelte";

	let { onclose }: { onclose: () => void } = $props();
	const app = useApp();
	const browser = app.transport.remoteInfo?.mode === "browser";
	const settings = $derived(app.settings?.music ?? DEFAULT_MUSIC);
	let url = $state("");
	let title = $state("");
	const parsed = $derived(parseYoutubeUrl(url.trim()));
	async function add(e: SubmitEvent) {
		e.preventDefault();
		if (parsed && (await app.music.addYoutube(url.trim(), title.trim() || null))) onclose();
	}
</script>

<Dialog title={t("music.addYoutubeTitle")} {onclose}>
	<form onsubmit={add}>
		{#if browser}
			<p role="status">{t("music.browserOnly")}</p>
		{:else if !settings.allowYoutubeEmbed}
			<p role="status">{t("music.ytOff")}</p>
			<div><Button onclick={() => app.change({ music: { ...settings, allowYoutubeEmbed: true } })}>{t("music.allowYoutube")}</Button></div>
		{/if}
		<TextField label={t("music.ytUrl")} bind:value={url} placeholder="https://www.youtube.com/watch?v=..." />
		<p class:wrong={url.trim() && !parsed} role="status">
			{#if parsed}{t("music.ytPreview", { id: parsed.videoId, start: parsed.startSeconds === null ? "0:00" : formatDuration(parsed.startSeconds) })}{:else if url.trim()}{t("music.ytInvalid")}{:else}{t("music.ytHint")}{/if}
		</p>
		<TextField label={t("music.titleOptional")} bind:value={title} maxlength={120} />
		<div class="end"><Button onclick={onclose}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!parsed}>{t("music.addYoutube")}</Button></div>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.wrong {
		color: var(--color-danger-text);
	}
	.end {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
