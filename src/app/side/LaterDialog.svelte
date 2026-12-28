<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { useApp } from "../state.svelte";

	/** Writes a message now that goes out by itself at a set time. */
	/** `literal` words came from a model or a script; they stay only words while nobody changes them. */
	let { story, channel, to, text: given, literal = false, attachments, onsaved, onclose }: { story: Story; channel: string; to: string[]; text: string; literal?: boolean; attachments: string[]; onsaved: () => void; onclose: () => void } = $props();
	const app = useApp();
	const MINUTE = 60_000;
	const local = (at: number) => new Date(at - new Date(at).getTimezoneOffset() * MINUTE).toISOString().slice(0, 16);
	const now = Date.now();
	const morning = () => {
		const at = new Date(now);
		if (at.getHours() >= 8) at.setDate(at.getDate() + 1);
		return at.setHours(8, 0, 0, 0);
	};
	const quick = [
		{ label: t("later.minutes", { count: "10" }), at: now + 10 * MINUTE },
		{ label: t("later.hour"), at: now + 60 * MINUTE },
		{ label: t("later.morning"), at: morning() },
	];
	let text = $state(untrack(() => given));
	let when = $state(local(now + 60 * MINUTE));
	let reply = $state(true);
	const at = $derived(new Date(when).getTime());
	const past = $derived(!Number.isFinite(at) || at < now - MINUTE);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		const body = text.trim() || (attachments.length ? t("phone.photo") : "");
		if (!body || past) return;
		onsaved();
		onclose();
		await app.later.add({ story: story.id, channel, to, body, attachments, at, reply, literalDraft: literal && text === given });
	}
</script>

<Dialog title={t("later.title")} {onclose}>
	<form onsubmit={submit}>
		<textarea rows="3" aria-label={t("phone.message")} placeholder={t("later.placeholder")} bind:value={text}></textarea>
		{#if attachments.length}<p>{t("later.pictures", { count: String(attachments.length) })}</p>{/if}
		<div class="quick">{#each quick as one (one.label)}<Button onclick={() => (when = local(one.at))}>{one.label}</Button>{/each}</div>
		<input type="datetime-local" aria-label={t("later.when")} required min={local(now)} bind:value={when} />
		<div class="reply"><span>{t("later.reply")}</span><Switch label={t("later.reply")} checked={reply} onchange={on => (reply = on)} /></div>
		<p>{t("later.help")}</p>
		<Button look="primary" type="submit" disabled={past || (!text.trim() && !attachments.length)}>{t("later.save")}</Button>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	textarea,
	input {
		width: 100%;
		min-height: var(--height-button);
		padding: var(--space-8) var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
	}
	textarea {
		resize: vertical;
	}
	.quick {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.reply {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
