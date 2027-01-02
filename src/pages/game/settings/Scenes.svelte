<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import type { GameMeta, GameScene } from "../meta/gameMeta";
	import Conditions from "./Conditions.svelte";
	import { moved } from "./order";

	/** Scenes in the order they are tried. The first that may begin does, and leads to the first open one after it. */
	let { game, places, music, now, save }: { game: GameMeta; places: string[]; music: string[]; /** The scene that is on. */ now: string | null; save: (change: Partial<GameMeta>) => void } = $props();
	let open = $state<string | null>(null);
	const scenes = $derived(game.scenes);
	const change = (id: string, next: Partial<GameScene>) => save({ scenes: scenes.map(s => (s.id === id ? { ...s, ...next } : s)) });
	const nameOf = (scene: GameScene) => scene.title || t("game.sceneUntitled");
	function add() {
		const id = crypto.randomUUID();
		save({ scenes: [...scenes, { id, title: "", place: null, when: [], brief: "", next: [] }] });
		open = id;
	}
	/** Ways that led to it go with it. */
	const remove = (id: string) => save({ scenes: scenes.filter(s => s.id !== id).map(s => ({ ...s, next: s.next.filter(n => n.sceneId !== id) })) });
	const others = (id: string) => scenes.filter(s => s.id !== id);
</script>

<p>{t("game.scenesHelp")}</p>
{#each scenes as scene, i (scene.id)}
	<article aria-label={nameOf(scene)}>
		<div class="head">
			<button type="button" class="name sc-press" aria-expanded={open === scene.id} onclick={() => (open = open === scene.id ? null : scene.id)}><span>{i + 1}</span><b>{nameOf(scene)}</b>{#if now === scene.id}<small>{t("game.sceneNow")}</small>{/if}</button>
			<IconButton icon="up" label={t("game.earlier", { name: nameOf(scene) })} disabled={i === 0} onclick={() => save({ scenes: moved(scenes, i, -1) })} />
			<IconButton icon="down" label={t("game.later", { name: nameOf(scene) })} disabled={i === scenes.length - 1} onclick={() => save({ scenes: moved(scenes, i, 1) })} />
			<IconButton icon="trash" label={t("game.sceneRemove", { name: nameOf(scene) })} onclick={() => remove(scene.id)} />
		</div>
		{#if open === scene.id}
			<TextField label={t("game.sceneTitle")} value={scene.title} maxlength={120} onchange={e => change(scene.id, { title: e.currentTarget.value.trim() })} />
			<label class="brief"><span>{t("game.sceneBrief")}</span><textarea class="sc-edge sc-field" rows="3" maxlength="4000" value={scene.brief} onchange={e => change(scene.id, { brief: e.currentTarget.value.trim() })}></textarea></label>
			<div class="pair">
				<label><span>{t("game.scenePlace")}</span><Select label={t("game.scenePlace")} value={scene.place ?? ""} options={[{ value: "", label: t("game.anywhere") }, ...[...new Set([...places, ...(scene.place ? [scene.place] : [])])].map(p => ({ value: p, label: p }))]} onchange={place => change(scene.id, { place: place || null })} /></label>
				{#if music.length}<label><span>{t("game.sceneMusic")}</span><Select label={t("game.sceneMusic")} value={scene.bgmCue ?? ""} options={[{ value: "", label: t("game.placeNoMusic") }, ...music.map(m => ({ value: m, label: m }))]} onchange={cue => change(scene.id, { bgmCue: cue || undefined })} /></label>{/if}
			</div>
			<Conditions label={t("game.sceneWhen")} when={scene.when} variables={game.variables} onchange={when => change(scene.id, { when })} />
			<div class="ways" role="group" aria-label={t("game.sceneNext")}>
				<span class="label">{t("game.sceneNext")}</span>
				{#each scene.next as way, w (w)}
					{@const setWay = (next: Partial<typeof way>) => change(scene.id, { next: scene.next.map((n, at) => (at === w ? { ...n, ...next } : n)) })}
					<div class="way">
						<div class="head"><Select label={t("game.sceneNext")} value={way.sceneId} options={[...others(scene.id).map(s => ({ value: s.id, label: nameOf(s) })), ...(scenes.some(s => s.id === way.sceneId) ? [] : [{ value: way.sceneId, label: t("game.sceneGone") }])]} onchange={sceneId => setWay({ sceneId })} /><IconButton icon="close" label={t("game.sceneNextRemove")} onclick={() => change(scene.id, { next: scene.next.filter((_, at) => at !== w) })} /></div>
						<Conditions label={t("game.sceneNextWhen")} when={way.when} variables={game.variables} onchange={when => setWay({ when })} />
					</div>
				{/each}
				<span><Button disabled={!others(scene.id).length} onclick={() => change(scene.id, { next: [...scene.next, { sceneId: others(scene.id)[0].id, when: [] }] })}>{t("game.sceneNextAdd")}</Button></span>
			</div>
		{/if}
	</article>
{/each}
<span><Button onclick={add}>{t("game.sceneAdd")}</Button></span>

<style>
	p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	article {
		display: grid;
		gap: var(--space-12);
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
		--color-input: var(--color-popover);
	}
	.head {
		display: flex;
		align-items: center;
	}
	.name {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		min-height: var(--height-button);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		text-align: left;
	}
	.name span,
	small,
	.label,
	label > span {
		color: var(--color-text-soft);
	}
	small {
		font: var(--text-caption);
	}
	b {
		overflow: hidden;
		font: var(--text-body-strong);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	label {
		display: grid;
		gap: var(--space-4);
	}
	textarea {
		width: 100%;
		padding: var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text);
		resize: vertical;
	}
	.pair {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-12);
	}
	.pair :global(select),
	.way :global(.head select) {
		background-color: var(--color-input);
	}
	.ways {
		display: grid;
		gap: var(--space-8);
	}
	.way {
		display: grid;
		gap: var(--space-8);
		padding-left: var(--space-12);
		border-left: var(--stroke-thick) solid var(--color-line);
	}
	.way .head {
		justify-content: space-between;
	}
</style>
