<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { base64, pick } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { refusalOf, sizeOf, stageSetOf, withStageSet, type HitZone, type StageSet } from "./clip";

	/** The moving pictures of someone and where they answer a touch. They stay with the person, for every story. */
	let { person, onclose }: { person: Person; onclose: () => void } = $props();
	const app = useApp();
	const set = $derived(stageSetOf(person));
	let marking = $state<HitZone | null>(null);
	let lines = $state("");
	const save = (change: Partial<StageSet>) => app.savePerson(person.id, { metaJson: withStageSet(person, { ...set, ...change }) });
	const nameFor = (file: File) => {
		const base = file.name.replace(/\.[^.]+$/, "").trim() || "clip";
		return set.clips.some(c => c.label === base) ? `${base} ${set.clips.length + 1}` : base;
	};
	async function add() {
		const clips = [...set.clips];
		for (const file of await pick("image/gif,image/webp,image/png,image/apng", true)) {
			const bytes = new Uint8Array(await file.arrayBuffer());
			const size = sizeOf(bytes);
			const refused = refusalOf(bytes, size);
			if (refused || !size) {
				showInfo(t(`game.clip.${refused ?? "format"}`, { name: file.name }));
				continue;
			}
			try {
				const { sha256 } = await app.commands.blobPutV1({ ...app.fence(), mimeType: file.type || "image/png", dataB64: await base64(file), scope: { kind: "global" } });
				clips.push({ label: nameFor(file), blobSha256: sha256, ...size });
			} catch (error) {
				showError(t("error.picture"), error);
			}
		}
		if (clips.length > set.clips.length) await save({ clips });
	}
	function drawn(e: MouseEvent) {
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const [w, h] = [0.3, 0.2];
		const at = (value: number, size: number) => Math.min(1 - size, Math.max(0, value - size / 2));
		lines = "";
		marking = { id: crypto.randomUUID(), label: "", x: at((e.clientX - box.left) / (box.width || 1), w), y: at((e.clientY - box.top) / (box.height || 1), h), width: w, height: h, clip: null, lines: [] };
	}
	async function keep() {
		if (!marking?.label.trim()) return;
		const zone = { ...marking, label: marking.label.trim(), lines: lines.split("\n").map(l => l.trim()).filter(Boolean) };
		marking = null;
		await save({ zones: [...set.zones.filter(z => z.id !== zone.id), zone] });
	}
	const edit = (zone: HitZone) => ((marking = { ...zone }), (lines = zone.lines.join("\n")));
</script>

<Dialog title={t("game.stageOf", { name: person.name })} wide {onclose}>
	<p class="help">{t("game.stageHelp")}</p>
	<ul>
		{#each set.clips as clip, i (clip.blobSha256 + clip.label)}
			<li><span class="thumb"><Picture sha256={clip.blobSha256} thumbnail /></span><TextField label={t("game.clipName")} bare value={clip.label} onchange={e => save({ clips: set.clips.map((c, at) => (at === i ? { ...c, label: e.currentTarget.value.trim() || c.label } : c)) })} /><IconButton icon="trash" label={t("game.clipRemove", { name: clip.label })} onclick={() => save({ clips: set.clips.filter((_, at) => at !== i) })} /></li>
		{/each}
	</ul>
	<Button onclick={add}>{t("game.clipAdd")}</Button>
	{#if set.clips[0]}
		<h3>{t("game.zones")}</h3>
		<p class="help">{t("game.zonesHelp")}</p>
		<div class="map">
			<button type="button" class="draw" aria-label={t("game.zoneAdd")} onclick={drawn}><Picture sha256={set.clips[0].blobSha256} /></button>
			{#each marking ? [...set.zones.filter(z => z.id !== marking!.id), marking] : set.zones as zone (zone.id)}
				<button type="button" class="zone" style:left="{zone.x * 100}%" style:top="{zone.y * 100}%" style:width="{zone.width * 100}%" style:height="{zone.height * 100}%" onclick={() => edit(zone)}>{zone.label}</button>
			{/each}
		</div>
		{#if marking}
			<form onsubmit={e => (e.preventDefault(), void keep())}>
				<TextField label={t("game.zoneName")} bind:value={marking.label} />
				<Select label={t("game.zoneClip")} value={marking.clip ?? ""} options={[{ value: "", label: t("game.zoneNoClip") }, ...set.clips.map(c => ({ value: c.label, label: c.label }))]} onchange={label => marking && (marking.clip = label || null)} />
				<TextField label={t("game.zoneLines")} rows={3} bind:value={lines} />
				<div class="end">
					{#if set.zones.some(z => z.id === marking?.id)}<Button look="danger" onclick={() => { const { id } = marking!; marking = null; void save({ zones: set.zones.filter(z => z.id !== id) }); }}>{t("stories.deleteConfirm")}</Button>{/if}
					<Button onclick={() => (marking = null)}>{t("common.cancel")}</Button>
					<Button look="primary" type="submit" disabled={!marking.label.trim()}>{t("common.save")}</Button>
				</div>
			</form>
		{/if}
	{/if}
</Dialog>

<style>
	ul {
		display: grid;
		gap: var(--space-8);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: var(--space-8);
	}
	.thumb {
		width: var(--size-app);
		height: var(--size-app);
		overflow: hidden;
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	.thumb :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	h3 {
		margin: 0;
		font: var(--text-section);
	}
	.help {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.map {
		position: relative;
		width: fit-content;
		max-width: 100%;
		margin: 0 auto;
	}
	.draw {
		display: block;
		padding: 0;
		border: 0;
		background: none;
		cursor: crosshair;
	}
	.draw :global(img) {
		max-width: 100%;
		max-height: 50vh;
	}
	.zone {
		position: absolute;
		overflow: hidden;
		border: var(--stroke-thick) dashed var(--color-on-picture);
		border-radius: var(--radius-control);
		background-color: var(--color-picture-tint);
		color: var(--color-on-picture);
		font: var(--text-caption-medium);
	}
	form {
		display: grid;
		gap: var(--space-12);
	}
	.end {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
