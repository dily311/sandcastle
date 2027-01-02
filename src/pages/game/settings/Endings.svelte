<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import TextField from "$/ui/TextField.svelte";
	import type { GameEnding, GameMeta } from "../meta/gameMeta";
	import Conditions from "./Conditions.svelte";
	import { moved } from "./order";

	/** When several hold at once, the first of the list is the one that is reached. */
	let { game, seen, save }: { game: GameMeta; seen: string[]; save: (change: Partial<GameMeta>) => void } = $props();
	const endings = $derived(game.endings.toSorted((a, b) => a.order - b.order));
	const put = (list: GameEnding[]) => save({ endings: list.map((e, order) => ({ ...e, order })) });
	const change = (id: string, next: Partial<GameEnding>) => put(endings.map(e => (e.id === id ? { ...e, ...next } : e)));
	const nameOf = (e: GameEnding) => e.title || t("game.endingUntitled");
</script>

<p>{t("game.endingsHelp")}</p>
{#each endings as ending, i (ending.id)}
	<article aria-label={nameOf(ending)}>
		<div class="head">
			<TextField label={t("game.endingTitle")} bare placeholder={t("game.endingTitle")} value={ending.title} maxlength={120} onchange={e => change(ending.id, { title: e.currentTarget.value.trim() })} />
			{#if seen.includes(ending.id)}<span class="seen"><Icon name="check" small />{t("game.endingSeen")}</span>{/if}
			<IconButton icon="up" label={t("game.earlier", { name: nameOf(ending) })} disabled={i === 0} onclick={() => put(moved(endings, i, -1))} />
			<IconButton icon="down" label={t("game.later", { name: nameOf(ending) })} disabled={i === endings.length - 1} onclick={() => put(moved(endings, i, 1))} />
			<IconButton icon="trash" label={t("game.endingRemove", { name: nameOf(ending) })} onclick={() => put(endings.filter(e => e.id !== ending.id))} />
		</div>
		<Conditions label={t("game.endingWhen")} when={ending.when} variables={game.variables} onchange={when => change(ending.id, { when })} />
	</article>
{/each}
<span><Button onclick={() => put([...endings, { id: crypto.randomUUID(), title: "", when: [], order: endings.length }])}>{t("game.endingAdd")}</Button></span>

<style>
	p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	article {
		display: grid;
		gap: var(--space-12);
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
		--color-input: var(--color-popover);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	.head > :global(label) {
		flex: 1;
	}
	.seen {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		color: var(--color-green-text);
		font: var(--text-caption-medium);
		white-space: nowrap;
	}
</style>
