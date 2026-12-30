<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import type { Condition, GameVariable } from "../meta/gameMeta";

	/** All of these have to be true. */
	let { label, when, variables, onchange }: { label: string; when: Condition[]; variables: GameVariable[]; onchange: (when: Condition[]) => void } = $props();
	const ops = { ">=": "game.op.atLeast", "<=": "game.op.atMost", "==": "game.op.is", has: "game.op.has" } as const;
	const typeOf = (key: string) => variables.find(v => v.key === key)?.type;
	const opsFor = (key: string): Condition["op"][] => (typeOf(key) === "number" ? [">=", "<=", "=="] : typeOf(key) === "list" ? ["has"] : ["==", "has"]);
	const change = (at: number, next: Partial<Condition>) => onchange(when.map((c, i) => (i === at ? { ...c, ...next } : c)));
	const valueFor = (key: string, text: string) => (typeOf(key) === "number" ? Number(text) || 0 : text);
	const fresh = (key: string): Condition => ({ variable: key, op: opsFor(key)[0], value: valueFor(key, "") });
	/** A name that was taken away since stays visible, so that it can be repaired. */
	const names = (key: string) => [...new Set([...variables.map(v => v.key), key])].map(name => ({ value: name, label: name }));
</script>

<div class="conditions" role="group" aria-label={label}>
	<span class="label">{label}</span>
	{#each when as one, i (i)}
		<div class="one">
			<Select label={t("game.variable")} value={one.variable} options={names(one.variable)} onchange={key => change(i, fresh(key))} />
			<Select label={t("game.op")} value={one.op} options={[...new Set([...opsFor(one.variable), one.op])].map(op => ({ value: op, label: t(ops[op]) }))} onchange={op => change(i, { op })} />
			<TextField label={t("game.value")} bare value={String(one.value)} inputmode={typeOf(one.variable) === "number" ? "numeric" : undefined} onchange={e => change(i, { value: valueFor(one.variable, e.currentTarget.value.trim()) })} />
			<IconButton icon="close" label={t("game.conditionRemove")} onclick={() => onchange(when.filter((_, at) => at !== i))} />
		</div>
	{/each}
	<span><Button disabled={!variables.length} onclick={() => onchange([...when, fresh(variables[0].key)])}>{t("game.conditionAdd")}</Button></span>
</div>

<style>
	.conditions {
		display: grid;
		gap: var(--space-8);
		width: 100%;
	}
	.label {
		color: var(--color-text-soft);
	}
	.one {
		display: grid;
		grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr) minmax(0, 1fr) auto;
		align-items: center;
		gap: var(--space-8);
	}
	.one :global(select) {
		min-width: 0;
		width: 100%;
		background-color: var(--color-input);
	}
	.one :global(div:has(> select)) {
		width: 100%;
	}
</style>
