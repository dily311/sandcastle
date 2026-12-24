<script lang="ts">
	import { untrack } from "svelte";
	import type { ClockDriverV1 as Driver, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const two = (n: number) => String(n).padStart(2, "0");
	/** What a date field holds: local time without a zone. */
	function local(ms: number) {
		const d = new Date(ms);
		return `${String(d.getFullYear()).padStart(4, "0")}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}`;
	}
	const before = untrack(() => local(Number(story.clock.effectiveClockAtMs)));
	let at = $state(before);
	/** Stories from elsewhere may be `manual`, which moves the same way. */
	let driver = $state<Driver>(untrack(() => (story.clock.driver === "realtime" ? "realtime" : "narrative")));
	const ms = $derived(new Date(at).getTime());

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (Number.isNaN(ms)) return;
		if (await app.setClock(story.id, { clockAtMs: at === before ? null : String(ms), driver })) onclose();
	}
</script>

<Dialog title={t("clock.title")} {onclose}>
	<form onsubmit={save}>
		<TextField label={t("side.time")} type="datetime-local" bind:value={at} />
		<div>
			<span aria-hidden="true">{t("clock.driver")}</span>
			<Select label={t("clock.driver")} value={driver} options={[{ value: "narrative", label: t("clock.narrative") }, { value: "realtime", label: t("clock.realtime") }]} onchange={next => (driver = next)} />
		</div>
		<div class="actions">
			<Button look="text" onclick={onclose}>{t("common.cancel")}</Button>
			<Button look="primary" type="submit" disabled={Number.isNaN(ms)}>{t("common.save")}</Button>
		</div>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		--field: var(--bg-sunken);
	}
	div {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	div :global(select) {
		width: 100%;
		height: 2.5rem;
		background: var(--bg-sunken);
		color: var(--text-primary);
	}
	.actions {
		flex-direction: row;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
