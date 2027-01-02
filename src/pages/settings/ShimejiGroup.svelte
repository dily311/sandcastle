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
	import IconButton from "$/ui/IconButton.svelte";
	import { sliceSheet } from "./spriteSheetSlicer";
	import Button from "$/ui/Button.svelte";
	import { ask } from "$/ui/asking.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	type Sequence = Pose | "fall" | "walkLeft" | number;
	type Slot = "still" | Sequence;
	let settings = $state<Settings>();
	const slots = $derived<Slot[]>(["still", ...poses, "walkLeft", "fall", ...(settings?.sprites.customActions ?? []).map((_, i) => i)]);
	const slotName = (slot: Slot) => typeof slot === "number" ? settings?.sprites.customActions[slot]?.name ?? "" : t(`shimeji.${slot}`);
	function sequence(s: Settings, slot: Sequence) {
		return typeof slot === "number" ? s.sprites.customActions[slot].slot : s.sprites[slot];
	}
	const app = useApp();
	const commands = app.commands;
	let friends = $state.raw<Friend[]>([]);
	let selected = $state<number | null>(null);
	let busy = $state(false);
	let loaded = $state(false);
	let images = $state<Record<string, Info>>({});
	let dropTarget = $state<Slot | null>(null);
	let drag: { pose: Sequence; index: number } | null = null;
	const people = $derived(app.people.filter(p => p.kind === "character" && !p.deletedAtMs));
	const available = $derived(people.filter(p => !friends.some(f => f.slot !== selected && f.settings.characterId === p.id)));
	const nameOf = (friend: Friend) => people.find(p => p.id === friend.settings.characterId)?.name ?? t("shimeji.friendName", { number: String(friend.slot + 1) });
	const hasArt = (s: Settings) => !!s.sprites.still || [...poses, "walkLeft" as const, "fall" as const].some(p => s.sprites[p].frames.length) || s.sprites.customActions.some(a => a.slot.frames.length);
	const character = $derived(people.find(p => p.id === settings?.characterId));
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
		return sequence(settings!, slot).frames.map(f => f.asset);
	}
	const used = $derived([...new Set(slots.flatMap(refs).map(keyOf))].reduce((sum, key) => sum + (images[key]?.decodedBytes ?? 0), 0));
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
			const stopped = settings.enabled && !friend.settings.enabled;
			settings.enabled = friend.settings.enabled;
			if (stopped) return;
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
			if (!await discardDraft()) return;
			const existing = new Set(friends.map(f => f.slot));
			const next = await commands.shimejiFriendAddV1("");
			const friend = next.find(f => !existing.has(f.slot));
			keep(next);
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
	function draftOf(friend: Friend) {
		return selected === friend.slot && settings ? settings : friend.settings;
	}
	async function apply(slot: number, draft: Settings, enabled: boolean) {
		try {
			const next = await commands.shimejiSettingsSetV1(slot, { ...$state.snapshot(draft), enabled });
			if (draft.enabled && !enabled) {
				keep(next, slot);
			} else {
				keep(next);
				const current = next.find(f => f.slot === slot);
				if (current && selected === slot) settings = structuredClone(current.settings);
			}
			showInfo(t("shimeji.saved"));
		} catch (error) {
			showError(t("shimeji.applyFailed"), error);
		}
	}
	function toggle(friend: Friend) {
		return run(() => friend.settings.enabled
			? apply(friend.slot, friend.settings, false)
			: apply(friend.slot, draftOf(friend), true));
	}
	function save(enabled: boolean) {
		return run(async () => {
			if (settings && selected !== null) await apply(selected, settings, enabled);
		});
	}

	function custom(s: Settings, frames: Settings["sprites"]["sit"]["frames"] = []) {
		s.sprites.customActions.push({
			name: t("shimeji.actionName", { number: String(s.sprites.customActions.length + 1) }),
			durationMs: 3000, weight: 20, slot: { frames, fps: 8, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 },
		});
	}
	function sheet(s: Settings) {
		return run(async () => {
			const [file] = await pick(".png,.webp", false);
			if (!file) return;
			const rows = await sliceSheet(file);
			if (!rows.some(row => row.length)) throw { code: "SHIMEJI_INVALID_ASSET" };
			const draft = structuredClone($state.snapshot(s));
			const slots = ["sit", "walkLeft", "walk", "sleep"] as const;
			for (const [i, row] of rows.entries()) {
				if (!row.length) continue;
				const frames = [];
				for (const png of row) {
					const info = await commands.shimejiImportAssetV1({ ext: "png", dataB64: await base64(png) });
					images[keyOf(info.asset)] = info;
					frames.push({ asset: info.asset, durationMs: null });
				}
				if (i === 0) draft.sprites.still = frames[0].asset;
				if (i === 3 && frames.length === 2 && draft.sprites.customActions.length < 12) custom(draft, frames.splice(1));
				draft.sprites[slots[i]].frames = frames;
				draft.sprites[slots[i]].fps = i === 0 ? 3 : 7;
			}
			settings = draft;
		});
	}

	function choose(slot: Slot, sha?: string, dropped?: File[]) {
		return run(async () => {
			if (!settings) return;
			const items: Info[] = [];
			if (sha) items.push(await commands.shimejiInspectBlobV1(sha));
			else {
				const files = dropped ?? await pick(".png,.gif,.webp", slot !== "still");
				if (!files.length) return;
				if (files.length > 120 || files.some(f => f.size > 12 * 1024 * 1024)) throw { code: "SHIMEJI_DECODE_BUDGET_EXCEEDED" };
				if (files.length > 1 && (slot === "still" || files.some(f => !/\.png$/i.test(f.name)))) throw { code: "SHIMEJI_INVALID_ASSET" };
				const seen = new Set<string>();
				let total = 0;
				for (const file of files) {
					const ext = file.name.split(".").pop()!.toLowerCase();
					const item = await commands.shimejiImportAssetV1({ ext, dataB64: await base64(file) });
					const key = keyOf(item.asset);
					if (!seen.has(key)) total += item.decodedBytes;
					seen.add(key);
					if (total > 32 * 1024 * 1024) throw { code: "SHIMEJI_DECODE_BUDGET_EXCEEDED" };
					items.push(item);
				}
			}
			for (const item of items) images[keyOf(item.asset)] = item;
			if (slot === "still") settings.sprites.still = items[0].asset;
			else sequence(settings, slot).frames = items.map(({ asset }) => ({ asset, durationMs: null }));
			if (settings.enabled && selected !== null) {
				if (over) throw { code: "SHIMEJI_DECODE_BUDGET_EXCEEDED" };
				await apply(selected, settings, true);
			}
		});
	}

	function external(e: DragEvent, slot: Slot) {
		if (drag !== null || !e.dataTransfer?.types.includes("Files")) return;
		e.preventDefault();
		if (busy) return;
		if (e.type === "drop") {
			dropTarget = null;
			void choose(slot, undefined, Array.from(e.dataTransfer.files));
		} else {
			dropTarget = slot;
		}
	}

	function reorder(e: DragEvent, slot: Sequence, index: number) {
		if (drag?.pose !== slot || busy) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.type === "drop") {
			move(slot, drag.index, index);
			drag = null;
		}
	}

	function move(pose: Sequence, from: number, to: number) {
		const frames = settings && sequence(settings, pose).frames;
		if (frames?.[from] && frames[to]) frames.splice(to, 0, frames.splice(from, 1)[0]);
	}
</script>

<Group>
	<Row label={t("shimeji.title")} help={t("shimeji.limit", { count: String(friends.length) })}>
		<IconButton icon="plus" label={t("shimeji.add")} disabled={!loaded || busy || friends.length >= 4} onclick={add} />
	</Row>
	{#if loaded && !friends.length}<p>{t("shimeji.empty")}</p>{/if}
	{#each friends as friend (friend.slot)}
		{@const name = nameOf(friend)}
		<Row label={name} help={t(friend.settings.enabled ? "shimeji.on" : "shimeji.off")}>
			<div class="controls">
				<Button disabled={busy} aria-label={t("shimeji.editOf", { name })} onclick={() => edit(friend)}>{t("shimeji.edit")}</Button>
				<Button disabled={busy || (!friend.settings.enabled && (!hasArt(draftOf(friend)) || (selected === friend.slot && (over || !used))))} aria-label={t(friend.settings.enabled ? "shimeji.stopOf" : "shimeji.startOf", { name })} onclick={() => toggle(friend)}>{t(friend.settings.enabled ? "shimeji.stop" : "shimeji.start")}</Button>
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
	<Group title={character?.name ?? t("shimeji.friendName", { number: String(selected + 1) })}>
		{@const s = settings}
		<p>{t("shimeji.format")} {t("shimeji.fallback")}</p>
		{#if s.enabled}<p>{t("shimeji.live")}</p>{/if}
		<Row label={t("shimeji.sheet")}><Button disabled={busy} onclick={() => sheet(s)}>{t("shimeji.asset")}</Button></Row>
		{#each slots as slot}
			{@const name = slotName(slot)}
			<div role="group" aria-label={name} class:target={dropTarget === slot}
				ondragover={e => external(e, slot)} ondrop={e => external(e, slot)}
				ondragleave={e => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) dropTarget = null; }}>
				{#if typeof slot === "number"}
					{@const behavior = s.sprites.customActions[slot]}
					<div class="controls">
						<input class="sc-pick" aria-label={t("shimeji.action")} maxlength="40" bind:value={behavior.name} disabled={busy} />
						<label>{t("shimeji.duration")} <input class="sc-pick" type="number" min="500" max="60000" bind:value={behavior.durationMs} disabled={busy} /></label>
						<label>{t("shimeji.weight")} <input class="sc-pick" type="number" min="0" max="100" bind:value={behavior.weight} disabled={busy} /></label>
						<IconButton icon="trash" label={t("shimeji.remove")} disabled={busy} onclick={() => s.sprites.customActions.splice(slot, 1)} />
					</div>
				{/if}
				<Row label={typeof slot === "number" ? t("shimeji.frames") : name}>
					<div class="controls">
						{#if slot === "still" && s.sprites.still}
							{#if src(s.sprites.still)}<img class="portrait" draggable="false" src={src(s.sprites.still)} alt={name} />{/if}
							<Button disabled={busy} onclick={() => s.sprites.still = null}>{t("shimeji.remove")}</Button>
						{/if}
						{#if choices.length > 1}<Select disabled={busy} label={name + " · " + t("shimeji.reuse")} value="" options={choices} onchange={hash => { if (hash) void choose(slot, hash); }} />{/if}
						<Button disabled={busy} aria-label={name + " · " + t("shimeji.asset")} onclick={() => choose(slot)}>{t("shimeji.asset")}</Button>
					</div>
				</Row>
				{#if slot !== "still" && sequence(s, slot).frames.length}
					{@const action = sequence(s, slot)}
					<div class="controls">
						{#each action.frames as frame, index}
							<div class="frame" role="group" aria-label={name + " " + (index + 1)} draggable={!busy}
								ondragstart={() => drag = { pose: slot, index }} ondragend={() => drag = null}
								ondragover={e => reorder(e, slot, index)} ondrop={e => reorder(e, slot, index)}>
								{#if src(frame.asset)}<img draggable="false" src={src(frame.asset)} alt={name + " " + (index + 1)} />{/if}
								{#if action.frames.length > 1}
									<input disabled={busy} class="sc-pick" aria-label={t("shimeji.duration")} type="number" min="42" max="60000" placeholder={String(Math.round(1000/action.fps))} value={frame.durationMs ?? ""} onchange={e => frame.durationMs = Number(e.currentTarget.value) || null} />
									<Button aria-label={t("shimeji.back")} disabled={busy || !index} onclick={() => move(slot, index, index - 1)}>←</Button>
									<Button aria-label={t("shimeji.forward")} disabled={busy || index === action.frames.length - 1} onclick={() => move(slot, index, index + 1)}>→</Button>
								{/if}
								<Button disabled={busy} aria-label={t("shimeji.remove")} onclick={() => action.frames.splice(index, 1)}>×</Button>
							</div>
						{/each}
					</div>
					<div class="controls">
						{#if action.frames.length > 1}<label>{t("shimeji.fps")} <input disabled={busy} class="sc-pick" type="number" min="1" max="24" bind:value={action.fps} /></label>{/if}
						{#each ["footAnchorX", "footAnchorY"] as axis}
							{@const key = axis === "footAnchorX" ? "footAnchorX" : "footAnchorY"}
							<label>{t(key === "footAnchorX" ? "shimeji.anchorX" : "shimeji.anchorY")} <input disabled={busy} class="sc-pick" type="number" min="0" max="100" value={(action[key] ?? (key === "footAnchorX" ? 0.5 : 1)) * 100} onchange={e => action[key] = Number(e.currentTarget.value) / 100} /></label>
						{/each}
						{t("shimeji.loop")}<Switch disabled={busy} label={name + " · " + t("shimeji.loop")} checked={action.loopMode} onchange={v => action.loopMode = v} />
					</div>
				{/if}
			</div>
		{/each}
		<Row label={t("shimeji.action")}><IconButton icon="plus" label={t("shimeji.actionAdd")} disabled={busy || s.sprites.customActions.length >= 12} onclick={() => custom(s)} /></Row>
		{#if !busy && missing.length}<p role="alert">{t("shimeji.missing", { slots: missing.map(slotName).join(", ") })}</p>{/if}
		{#if over}<p role="alert">{t("error.SHIMEJI_DECODE_BUDGET_EXCEEDED")}</p>{/if}
		<Row label={t("shimeji.size")}><Select disabled={busy} label={t("shimeji.size")} value={String(s.scale)} options={scales.map(x => ({ value: String(x), label: x + "×" }))} onchange={v => s.scale = Number(v)} /></Row>
		<Row label={t("shimeji.top")}><Switch disabled={busy} label={t("shimeji.top")} checked={s.alwaysOnTop} onchange={v => s.alwaysOnTop = v} /></Row>
		<Row label={t("shimeji.reduce")}><Switch disabled={busy} label={t("shimeji.reduce")} checked={s.reducedMotion} onchange={v => s.reducedMotion = v} /></Row>
		<Row label={t("shimeji.through")}><Switch disabled={busy} label={t("shimeji.through")} checked={s.clickThrough} onchange={v => s.clickThrough = v} /></Row>
		<Row label={t("shimeji.character")} field>
			<Select disabled={busy} label={t("shimeji.character")} value={s.characterId} options={[{ label: t("shimeji.noCharacter"), value: "" }, ...(s.characterId && !character ? [{ value: s.characterId, label: t("shimeji.missingCharacter") }] : []), ...available.map(p => ({ value: p.id, label: p.name }))]} onchange={id => s.characterId = id} />
		</Row>
		{#if !used && !busy}<p>{t("error.SHIMEJI_NO_VALID_ASSET")}</p>{/if}
		<div class="controls">
			<Button disabled={busy || over || (s.enabled && !used)} onclick={() => save(s.enabled)}>{t("shimeji.save")}</Button>
			{#if !s.enabled}<Button look="primary" disabled={busy || !used || over} onclick={() => save(true)}>{t("shimeji.start")}</Button>{/if}
		</div>
	</Group>
{/if}

<style>
	.target { background: var(--color-accent-soft); border-radius: var(--radius-control); }
	.controls, .frame { display: flex; gap: var(--space-6); flex-wrap: wrap; align-items: center; }
	.controls { padding-block: var(--space-4); }
	.frame { cursor: grab; padding: var(--space-4); background: var(--color-sunken); border-radius: var(--radius-control); }
	img { width: var(--space-48); height: var(--space-48); object-fit: contain; }
	.portrait { width: var(--width-cell); height: var(--width-cell); }
	input { width: var(--width-cell); padding: var(--space-6); }
	p, .controls { font: var(--text-caption); color: var(--color-text-soft); }
</style>
