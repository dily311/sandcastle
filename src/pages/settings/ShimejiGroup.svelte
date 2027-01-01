<script lang="ts">
	import { onMount } from "svelte";
	import { isTauri } from "@tauri-apps/api/core";
	import { listen } from "@tauri-apps/api/event";
	import { base64, pick } from "$/app/files";
	import { stageSetOf } from "$/pages/game/live/clip";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import type { ShimejiAssetInfoV1 as Info, ShimejiAssetRefV1 as Asset, ShimejiSettingsV1_Serialize as Settings, ShimejiFriendV1_Serialize as Friend } from "$/lib/bindings";
	import { keyOf, poses, scales, type Pose } from "$/widget/shimeji/shimejiMachine";
	import { t } from "$/i18n/index.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Button from "$/ui/Button.svelte";
	import { ask } from "$/ui/asking.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	type Slot = "still" | Pose;
	const slots: Slot[] = ["still", ...poses];
	const app = useApp();
	const commands = app.commands;
	let friends = $state.raw<Friend[]>([]);
	let settings = $state<Settings>();
	let selected = $state<number | null>(null);
	let adding = $state(false);
	let candidate = $state("");
	let busy = $state(false);
	let loaded = $state(false);
	let images = $state<Record<string, Info>>({});
	let drag: { pose: Pose; index: number } | null = null;
	const people = $derived(app.people.filter(p => p.kind === "character" && !p.deletedAtMs));
	const available = $derived(people.filter(p => !friends.some(f => f.settings.characterId === p.id)));
	const nameOf = (friend: Friend) => people.find(p => p.id === friend.settings.characterId)?.name ?? t("shimeji.missingCharacter");
	const hasArt = (s: Settings) => !!s.sprites.still || poses.some(p => s.sprites[p].frames.length);
	const character = $derived(people.find(p => p.id === settings?.characterId));
	const unassigned = $derived(friends.some(f => f.slot === selected && !f.settings.characterId));
	const art = $derived(character && assetsOf(character));
	const choices = $derived([
		{ label: t("shimeji.reuse"), value: "" },
		...(art?.avatar ? [{ label: t("shimeji.avatar"), value: art.avatar }] : []),
		...(art?.expressions.map(x => ({ label: x.label, value: x.blobSha256 })) ?? []),
		...stageSetOf(character).clips.map(x => ({ label: x.label, value: x.blobSha256 })),
	].filter((item, i, all) => all.findIndex(x => x.value === item.value) === i));

	function refs(slot: Slot): Asset[] {
		const sprites = settings?.sprites;
		if (!sprites) return [];
		if (slot === "still") return sprites.still ? [sprites.still] : [];
		return sprites[slot].frames.map(f => f.asset);
	}
	const used = $derived(slots.flatMap(refs).reduce((sum, a) => sum + (images[keyOf(a)]?.decodedBytes ?? 0), 0));
	const missing = $derived(slots.filter(slot => refs(slot).some(a => !images[keyOf(a)])));
	const over = $derived(used > 32 * 1024 * 1024);
	const src = (a: Asset) => {
		const image = images[keyOf(a)];
		return image ? "data:" + image.mimeType + ";base64," + image.dataB64 : "";
	};

	async function run(job: () => Promise<void>) {
		if (busy) return;
		busy = true;
		try { await job(); }
		catch (error) { showError(t("shimeji.title"), error); }
		finally { busy = false; }
	}
	onMount(() => {
		void run(async () => { friends = await commands.shimejiSettingsGetV1(); loaded = true; });
	});

	function keep(next: Friend[], changed?: number) {
		friends = next;
		if (selected === null) return;
		const friend = next.find(f => f.slot === selected);
		if (!friend) { selected = null; settings = undefined; images = {}; return; }
		if (settings && changed === selected) {
			settings.enabled = friend.settings.enabled;
			settings.clickThrough = friend.settings.clickThrough;
			settings.scale = friend.settings.scale;
			settings.placement = structuredClone(friend.settings.placement);
		}
	}

	$effect(() => {
		if (!friends.some(f => f.settings.enabled) || !isTauri()) return;
		let live = true;
		const stop = listen<number>("shimeji:changed", async ({ payload }) => {
			const current = await commands.shimejiSettingsGetV1();
			if (live) keep(current, payload);
		});
		const files = listen<number>("shimeji:assets", ({ payload }) => {
			if (!live || selected !== payload) return;
			images = {};
			void run(preview);
		});
		return () => { live = false; void stop.then(off => off()); void files.then(off => off()); };
	});

	async function preview() {
		if (selected === null) return;
		const friend = selected;
		for (const asset of slots.flatMap(refs)) {
			const key = keyOf(asset);
			if (images[key]) continue;
			try {
				const item = await commands.shimejiFriendAssetV1(friend, $state.snapshot(asset));
				if (selected === friend) images[key] = item;
			} catch { /* The affected slots are listed together below. */ }
		}
	}

	async function openEditor(friend: Friend) {
		selected = friend.slot;
		settings = structuredClone(friend.settings);
		images = {};
		await preview();
	}
	async function discardDraft() {
		const old = friends.find(f => f.slot === selected)?.settings;
		if (!settings || !old || JSON.stringify($state.snapshot(settings)) === JSON.stringify(old)) return true;
		return (await ask({ kind: "confirm", title: t("shimeji.discard"), yes: t("shimeji.discardYes"), no: t("common.cancel") })) !== null;
	}
	function edit(friend: Friend) {
		return run(async () => {
			if (!await discardDraft()) return;
			if (selected === friend.slot) { selected = null; settings = undefined; images = {}; }
			else await openEditor(friend);
		});
	}
	function add() {
		return run(async () => {
			if (!candidate || !available.some(p => p.id === candidate) || !await discardDraft()) return;
			const id = candidate;
			const next = await commands.shimejiFriendAddV1(id);
			keep(next);
			candidate = "";
			adding = false;
			const friend = next.find(f => f.settings.characterId === id);
			if (friend) await openEditor(friend);
		});
	}
	async function remove(friend: Friend) {
		const yes = await ask({ kind: "confirm", title: t("shimeji.removeTitle", { name: nameOf(friend) }), body: t("shimeji.removeBody"), yes: t("shimeji.remove"), no: t("common.cancel") });
		if (yes === null) return;
		return run(async () => { keep(await commands.shimejiFriendRemoveV1(friend.slot)); });
	}
	function recover(friend: Friend, primary: boolean) {
		return run(async () => {
			const current = await (primary ? commands.shimejiBringToPrimaryV1(friend.slot) : commands.shimejiRecoverControlsV1(friend.slot));
			keep(current, friend.slot);
			showInfo(t("shimeji.saved"));
		});
	}
	function toggle(friend: Friend) {
		return run(async () => {
			keep(await commands.shimejiSettingsSetV1(friend.slot, { ...friend.settings, enabled: !friend.settings.enabled }), friend.slot);
			showInfo(t("shimeji.saved"));
		});
	}
	function save(enabled: boolean) {
		return run(async () => {
			if (!settings || selected === null) return;
			const next = await commands.shimejiSettingsSetV1(selected, { ...$state.snapshot(settings), enabled });
			keep(next);
			const current = next.find(f => f.slot === selected);
			if (current) settings = structuredClone(current.settings);
			showInfo(t("shimeji.saved"));
		});
	}

	function choose(slot: Slot, sha?: string) {
		return run(async () => {
			if (!settings) return;
			const items: Info[] = [];
			if (sha) items.push(await commands.shimejiInspectBlobV1(sha));
			else {
				const files = await pick(".png,.gif,.webp", slot !== "still");
				if (!files.length) return;
				if (files.length > 120 || files.some(f => f.size > 12 * 1024 * 1024)) throw { code: "SHIMEJI_DECODE_BUDGET_EXCEEDED" };
				if (files.length > 1 && files.some(f => !/\.png$/i.test(f.name))) throw { code: "SHIMEJI_INVALID_ASSET" };
				let total = 0;
				for (const file of files) {
					const ext = file.name.split(".").pop()!.toLowerCase();
					const item = await commands.shimejiImportAssetV1({ ext, dataB64: await base64(file) });
					total += item.decodedBytes;
					if (total > 32 * 1024 * 1024) throw { code: "SHIMEJI_DECODE_BUDGET_EXCEEDED" };
					items.push(item);
				}
			}
			for (const item of items) images[keyOf(item.asset)] = item;
			if (slot === "still") settings.sprites.still = items[0].asset;
			else settings.sprites[slot].frames = items.map(({ asset }) => ({ asset, durationMs: null }));
		});
	}

	function move(pose: Pose, from: number, to: number) {
		const frames = settings?.sprites[pose].frames;
		if (frames?.[from] && frames[to]) frames.splice(to, 0, frames.splice(from, 1)[0]);
	}
</script>

<Group title={t("shimeji.title")}>
	<Row label={t("shimeji.title")} help={t("shimeji.limit", { count: String(friends.length) })}>
		<Button look="primary" disabled={!loaded || busy || friends.length >= 4 || !available.length} onclick={() => { adding = !adding; candidate = ""; }}><Icon name="plus" small />{t("shimeji.add")}</Button>
	</Row>
	{#if adding}
		<Row label={t("shimeji.character")} field>
			<Select disabled={busy} label={t("shimeji.character")} value={candidate} options={[{ label: t("shimeji.choose"), value: "" }, ...available.map(p => ({ value: p.id, label: p.name }))]} onchange={id => candidate = id} />
		</Row>
		<div class="controls">
			<Button onclick={() => { adding = false; candidate = ""; }}>{t("common.cancel")}</Button>
			<Button look="primary" disabled={busy || !candidate} onclick={add}>{t("shimeji.addConfirm")}</Button>
		</div>
	{/if}
	{#if loaded && !friends.length}<p>{t("shimeji.empty")}</p>{/if}
	{#if loaded && !available.length && friends.length < 4}<p>{t("shimeji.noCharacters")}</p>{/if}
	{#each friends as friend (friend.slot)}
		{@const name = nameOf(friend)}
		<Row label={name} help={t(friend.settings.enabled ? "shimeji.on" : "shimeji.off")}>
			<div class="controls">
				<Button disabled={busy} aria-label={t("shimeji.editOf", { name })} onclick={() => edit(friend)}>{t("shimeji.edit")}</Button>
				<Button disabled={busy || (!friend.settings.enabled && (!hasArt(friend.settings) || !friend.settings.characterId))} aria-label={t(friend.settings.enabled ? "shimeji.stopOf" : "shimeji.startOf", { name })} onclick={() => toggle(friend)}>{t(friend.settings.enabled ? "shimeji.stop" : "shimeji.start")}</Button>
				<Menu icon="dots" label={t("shimeji.menuOf", { name })} items={[
					{ label: t("shimeji.recover"), icon: "refresh", disabled: busy, run: () => recover(friend, false) },
					{ label: t("shimeji.primary"), icon: "forward", disabled: busy, run: () => recover(friend, true) },
					{ label: t("shimeji.remove"), icon: "trash", danger: true, separated: true, disabled: busy, run: () => remove(friend) },
				]} />
			</div>
		</Row>
	{/each}
</Group>
{#if selected !== null && settings}
	<Group title={character?.name ?? t("shimeji.missingCharacter")}>
		{@const s = settings}
		{#if unassigned}
			<Row label={t("shimeji.character")} field>
				<Select disabled={busy} label={t("shimeji.character")} value={s.characterId} options={[{ label: t("shimeji.choose"), value: "" }, ...available.map(p => ({ value: p.id, label: p.name }))]} onchange={id => s.characterId = id} />
			</Row>
		{/if}
		<p>{t("shimeji.format")} {t("shimeji.fallback")}</p>
		{#each slots as slot}
			{@const name = t(`shimeji.${slot}`)}
			<Row label={name}>
				<div class="controls">
					{#if slot === "still" && s.sprites.still}
						{#if src(s.sprites.still)}<img class="portrait" src={src(s.sprites.still)} alt={name} />{/if}
						<Button onclick={() => s.sprites.still = null}>{t("shimeji.remove")}</Button>
					{/if}
					{#if choices.length > 1}<Select disabled={busy} label={name + " · " + t("shimeji.reuse")} value="" options={choices} onchange={hash => { if (hash) void choose(slot, hash); }} />{/if}
					<Button disabled={busy} aria-label={name + " · " + t("shimeji.asset")} onclick={() => choose(slot)}>{t("shimeji.asset")}</Button>
				</div>
			</Row>
			{#if slot !== "still" && s.sprites[slot].frames.length}
				{@const action = s.sprites[slot]}
				<div class="controls">
					{#each action.frames as frame, index}
						<div class="frame" role="group" aria-label={name + " " + (index + 1)} draggable="true"
							ondragstart={() => drag = { pose: slot, index }} ondragend={() => drag = null}
							ondragover={e => e.preventDefault()} ondrop={e => { e.preventDefault(); if (drag?.pose === slot) move(slot, drag.index, index); }}>
							{#if src(frame.asset)}<img draggable="false" src={src(frame.asset)} alt={name + " " + (index + 1)} />{/if}
							{#if action.frames.length > 1}
								<input class="sc-pick" aria-label={t("shimeji.duration")} type="number" min="42" max="60000" placeholder={String(Math.round(1000/action.fps))} value={frame.durationMs ?? ""} onchange={e => frame.durationMs = Number(e.currentTarget.value) || null} />
								<Button aria-label={t("shimeji.back")} disabled={!index} onclick={() => move(slot, index, index - 1)}>←</Button>
								<Button aria-label={t("shimeji.forward")} disabled={index === action.frames.length - 1} onclick={() => move(slot, index, index + 1)}>→</Button>
							{/if}
							<Button aria-label={t("shimeji.remove")} onclick={() => action.frames.splice(index, 1)}>×</Button>
						</div>
					{/each}
				</div>
				<div class="controls">
					{#if action.frames.length > 1}<label>{t("shimeji.fps")} <input class="sc-pick" type="number" min="1" max="24" bind:value={action.fps} /></label>{/if}
					{#each ["footAnchorX", "footAnchorY"] as axis}
						{@const key = axis === "footAnchorX" ? "footAnchorX" : "footAnchorY"}
						<label>{t(key === "footAnchorX" ? "shimeji.anchorX" : "shimeji.anchorY")} <input class="sc-pick" type="number" min="0" max="100" value={(action[key] ?? 0) * 100} onchange={e => action[key] = Number(e.currentTarget.value) / 100} /></label>
					{/each}
					{t("shimeji.loop")}<Switch label={name + " · " + t("shimeji.loop")} checked={action.loopMode} onchange={v => action.loopMode = v} />
				</div>
			{/if}
		{/each}
		{#if !busy && missing.length}<p role="alert">{t("shimeji.missing", { slots: missing.map(x => t(`shimeji.${x}`)).join(", ") })}</p>{/if}
		{#if over}<p role="alert">{t("error.SHIMEJI_DECODE_BUDGET_EXCEEDED")}</p>{/if}
		<Row label={t("shimeji.size")}><Select disabled={busy} label={t("shimeji.size")} value={String(s.scale)} options={scales.map(x => ({ value: String(x), label: x + "×" }))} onchange={v => s.scale = Number(v)} /></Row>
		<Row label={t("shimeji.top")}><Switch label={t("shimeji.top")} checked={s.alwaysOnTop} onchange={v => s.alwaysOnTop = v} /></Row>
		<Row label={t("shimeji.reduce")}><Switch label={t("shimeji.reduce")} checked={s.reducedMotion} onchange={v => s.reducedMotion = v} /></Row>
		<Row label={t("shimeji.through")}><Switch label={t("shimeji.through")} checked={s.clickThrough} onchange={v => s.clickThrough = v} /></Row>
		<Row label={t("shimeji.budget", { used: (used / 1048576).toFixed(2) })} help={!used ? t("error.SHIMEJI_NO_VALID_ASSET") : undefined}>
			<div class="controls">
				<Button disabled={busy || over || (s.enabled && (!character || !used))} onclick={() => save(s.enabled)}>{t("shimeji.save")}</Button>
				{#if !s.enabled}<Button look="primary" disabled={busy || !character || !used || over} onclick={() => save(true)}>{t("shimeji.start")}</Button>{/if}
			</div>
		</Row>
	</Group>
{/if}

<style>
	.controls, .frame { display: flex; gap: var(--space-6); flex-wrap: wrap; align-items: center; }
	.controls { padding-block: var(--space-4); }
	.frame { cursor: grab; padding: var(--space-4); background: var(--color-sunken); border-radius: var(--radius-control); }
	img { width: var(--space-48); height: var(--space-48); object-fit: contain; }
	.portrait { width: var(--width-cell); height: var(--width-cell); }
	input { width: var(--width-cell); padding: var(--space-6); }
	p, .controls { font: var(--text-caption); color: var(--color-text-soft); }
</style>
