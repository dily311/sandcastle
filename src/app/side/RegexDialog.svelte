<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { placements, type Script } from "./regexes";

	let { script, onsave, onclose }: { script: Script; onsave: (script: Script) => void; onclose: () => void } = $props();
	let draft = $state(untrack(() => ({ ...script, placement: [...script.placement] })));
	const depth = (n: number | null) => (n === null ? "" : String(n));
	let least = $state(untrack(() => depth(script.minDepth)));
	let most = $state(untrack(() => depth(script.maxDepth)));
	const target = $derived(draft.markdownOnly ? "display" : draft.promptOnly ? "prompt" : "both");
	const number = (text: string) => (/^\d+$/.test(text.trim()) ? Number(text) : null);

	function save(e: SubmitEvent) {
		e.preventDefault();
		if (!draft.scriptName.trim() || !draft.findRegex.trim()) return;
		onsave({ ...$state.snapshot(draft), scriptName: draft.scriptName.trim(), minDepth: number(least), maxDepth: number(most) });
		onclose();
	}
</script>

<Dialog title={t(script.findRegex ? "regex.edit" : "regex.new")} {onclose}>
	<form onsubmit={save}>
		<TextField label={t("providers.name")} bind:value={draft.scriptName} />
		<TextField label={t("regex.find")} placeholder={"/<think>[\\s\\S]*?<\\/think>/g"} bind:value={draft.findRegex} />
		<TextField label={t("regex.replace")} rows={2} bind:value={draft.replaceString} />
		<fieldset>
			<legend>{t("regex.placement")}</legend>
			{#each placements as place (place)}
				<label><input type="checkbox" value={place} bind:group={draft.placement} />{t(`regex.${place}`)}</label>
			{/each}
		</fieldset>
		<div class="field">
			<span aria-hidden="true">{t("regex.target")}</span>
			<Select
				label={t("regex.target")}
				value={target}
				options={(["both", "prompt", "display"] as const).map(value => ({ value, label: t(`regex.${value}`) }))}
				onchange={value => {
					draft.promptOnly = value === "prompt";
					draft.markdownOnly = value === "display";
				}}
			/>
			{#if draft.markdownOnly}<p>{t("regex.displayLater")}</p>{/if}
		</div>
		<div class="two">
			<TextField label={t("regex.minDepth")} inputmode="numeric" bind:value={least} />
			<TextField label={t("regex.maxDepth")} inputmode="numeric" bind:value={most} />
		</div>
		<div class="actions">
			<Button look="text" onclick={onclose}>{t("common.cancel")}</Button>
			<Button look="primary" type="submit" disabled={!draft.scriptName.trim() || !draft.findRegex.trim() || !draft.placement.length}>{t("common.save")}</Button>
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
	fieldset {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1) var(--space-4);
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
		font-size: var(--fs-secondary);
	}
	legend,
	.field span,
	p {
		padding: 0 0 var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	fieldset label {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 2rem;
	}
	fieldset input {
		accent-color: var(--accent);
	}
	.field {
		display: flex;
		flex-direction: column;
	}
	.field :global(select) {
		width: 100%;
		background: var(--bg-sunken);
	}
	.two {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-3);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
