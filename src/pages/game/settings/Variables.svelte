<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { shownAs, visibilities, type GameMeta, type GameVariable, type VariableType } from "../meta/gameMeta";

	/** The values that change as the story goes on. */
	let { game, save }: { game: GameMeta; save: (change: Partial<GameMeta>) => void } = $props();
	const types: VariableType[] = ["number", "text", "list"];
	let key = $state("");
	const taken = $derived(game.variables.some(v => v.key === key.trim()));

	function add() {
		const name = key.trim();
		if (!name || taken) return;
		key = "";
		void save({ variables: [...game.variables, { key: name, type: "number", initial: "0", show: "status", visibility: "system" }] });
	}
	const change = (at: number, next: Partial<GameVariable>) => save({ variables: game.variables.map((v, i) => (i === at ? { ...v, ...next } : v)) });
	const bound = (text: string) => (text.trim() && Number.isFinite(Number(text)) ? Number(text) : undefined);
</script>

<p>{t("game.variablesHelp")}</p>
{#each game.variables as one, i (one.key)}
	<fieldset>
		<legend>{one.key}</legend>
		<Select label={t("game.type")} value={one.type} options={types.map(x => ({ value: x, label: t(`game.type.${x}`) }))} onchange={type => change(i, { type, initial: type === "list" ? "[]" : type === "number" ? "0" : "", min: undefined, max: undefined })} />
		<Select label={t("game.shown")} value={one.show} options={shownAs.map(x => ({ value: x, label: t(`game.shown.${x}`) }))} onchange={show => change(i, { show })} />
		<Select label={t("game.visibility")} value={one.visibility ?? "system"} options={visibilities.map(x => ({ value: x, label: t(`game.visibility.${x}`) }))} onchange={visibility => change(i, { visibility })} />
		<IconButton icon="trash" label={t("game.variableRemove", { name: one.key })} onclick={() => save({ variables: game.variables.filter((_, at) => at !== i) })} />
		<TextField label={t(one.type === "list" ? "game.initialList" : "game.initial")} value={one.type === "list" ? (JSON.parse(one.initial || "[]") as string[]).join(", ") : one.initial} onchange={e => change(i, { initial: one.type === "list" ? JSON.stringify(e.currentTarget.value.split(",").map(x => x.trim()).filter(Boolean)) : e.currentTarget.value })} />
		{#if one.type === "number"}
			<TextField label={t("game.min")} inputmode="numeric" value={String(one.min ?? "")} onchange={e => change(i, { min: bound(e.currentTarget.value) })} />
			<TextField label={t("game.max")} inputmode="numeric" value={String(one.max ?? "")} onchange={e => change(i, { max: bound(e.currentTarget.value) })} />
		{/if}
	</fieldset>
{/each}
<form onsubmit={e => (e.preventDefault(), add())}><TextField label={t("game.variableName")} bind:value={key} maxlength={128} /><Button type="submit" disabled={!key.trim() || taken}>{t("story.add")}</Button></form>

<style>
	p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	fieldset {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: var(--space-8);
		min-width: 0;
		margin: 0;
		padding: var(--space-12);
		border: 0;
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
		--color-input: var(--color-popover);
	}
	fieldset :global(select) {
		background-color: var(--color-input);
	}
	legend {
		float: left;
		width: 100%;
		padding: 0;
		font: var(--text-body-strong);
	}
	form {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: end;
		gap: var(--space-8);
	}
</style>
