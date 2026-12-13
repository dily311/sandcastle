<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ChevronDown, ChevronRight, ImagePlus, Trash2 } from "@lucide/svelte";
	import type { AvatarFit } from "$/ipc/bindings";
	import { Avatar, AvatarEditorDialog, Badge, ColorPicker, Field, IconButton, Input, Switch, TagInput, Textarea } from "$shared/ui";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { library } from "$/features/character/library.svelte";
	import { splitPerson } from "$/features/character/castLook";
	import { castStore } from "$/features/character/castStore.svelte";
	import { castEditor, castFit, castSummary, isValidName } from "./cast.svelte";
	import type { CastMember } from "./types";

	interface Props {
		member: CastMember;
		open?: boolean;
		ontoggle: () => void;
		onchange?: () => void;
		here?: { on: boolean; set: (on: boolean) => void };
	}
	let { member, open = false, ontoggle, onchange, here }: Props = $props();

	// svelte-ignore state_referenced_locally
	let draft = $state<CastMember>(structuredClone($state.snapshot(member)));
	// svelte-ignore state_referenced_locally
	let saved = $state(JSON.stringify(member));
	let saving = $state(false);
	let failed = $state(false);

	$effect(() => {
		const s = JSON.stringify(member);
		if (s !== saved && !saving) {
			draft = structuredClone($state.snapshot(member));
			saved = s;
		}
	});

	const dirty = $derived(JSON.stringify(draft) !== saved);
	const valid = $derived(isValidName(draft.name));

	$effect(() => {
		if (!dirty || !valid) return;
		const t = setTimeout(save, 600);
		return () => clearTimeout(t);
	});
	async function save() {
		if (saving || !isValidName(draft.name)) return;
		saving = true;
		failed = false;
		const sent = JSON.stringify(draft);
		try {
			const r = await castEditor.save($state.snapshot(draft) as CastMember);
			saved = JSON.stringify(r);
			if (JSON.stringify(draft) === sent) draft = structuredClone(r);
			onchange?.();
		} catch {
			failed = true;
		} finally {
			saving = false;
		}
	}

	let avatarOpen = $state(false);
	const fit = $derived(castFit(draft.avatarFit));
	function saveAvatar(r: { path: string | null; fit: AvatarFit | null }) {
		draft.avatar = r.path;
		draft.avatarFit = r.fit ? JSON.stringify(r.fit) : null;
	}
	async function remove() {
		const message = $_("cast.deleteMsg", { values: { name: draft.name } });
		const ok = await confirmAction({ title: $_("cast.deleteTitle"), message, confirmLabel: $_("common.delete"), danger: true });
		if (!ok) return;
		await castEditor.remove(draft.id);
		onchange?.();
	}

	const ownerCharId = $derived(member.characterId ?? library.story(member.conversationId)?.people?.[0] ?? null);
	$effect(() => {
		if ((open || avatarOpen) && ownerCharId && !library.images[ownerCharId]) void library.loadImages(ownerCharId);
	});
	const people = (names: string[]) => [[library.character(ownerCharId)?.name ?? ""], names.map((n) => n.trim()).filter(Boolean)];
	function assetsOf(names: string[]) {
		const p = people(names);
		return (library.images[ownerCharId ?? ""] ?? []).filter((a) => splitPerson(a.key, p)?.index === 1);
	}
	const assets = $derived(assetsOf([draft.name, ...draft.aliases]));
	const assetTabs = $derived([{ id: "assets", label: $_("charEditor.assetsTab"), images: (library.images[ownerCharId ?? ""] ?? []).map((a) => ({ path: a.path, label: a.key })) }]);

	let nameBefore = "";
	async function renameAssets() {
		const before = nameBefore;
		const after = draft.name.trim();
		nameBefore = after;
		if (!before || !after || before === after || !isValidName(after)) return;
		const old = assetsOf([before]);
		if (!old.length) return;
		const ok = await confirmAction({
			title: $_("cast.renameAssetsTitle"),
			message: $_("cast.renameAssetsMsg", { values: { count: old.length, from: before, to: after } }),
			confirmLabel: $_("cast.renameAssetsConfirm"),
		});
		if (!ok) return;
		for (const a of old) {
			const tail = splitPerson(a.key, people([before]))?.tail ?? "";
			await library.updateImage(a, { key: after + tail });
		}
		castStore.forget();
	}
	const status = $derived(saving ? $_("cast.statusSaving") : failed ? $_("cast.statusFailed") : !valid ? $_("cast.statusInvalid") : dirty ? $_("cast.statusEditing") : $_("cast.statusSaved"));
</script>

<li class="member" class:open class:off={!draft.enabled || (here && !here.on)}>
	<div class="head">
		{#if here}
			<Switch checked={here.on && draft.enabled} disabled={!draft.enabled} label={$_("cast.hereAria", { values: { name: draft.name } })} hideLabel onchange={(v) => here.set(v)} />
		{:else}
			<Switch bind:checked={draft.enabled} label={$_("cast.enableAria", { values: { name: draft.name } })} hideLabel />
		{/if}
		<button type="button" class="toggle" aria-expanded={open} onclick={ontoggle}>
			{#if open}<ChevronDown />{:else}<ChevronRight />{/if}
			<Avatar name={draft.name} src={fileSrc(draft.avatar)} color={draft.color} size={28} {fit} />
			<span class="t">
				<b>{draft.name || $_("cast.unnamed")}</b>
				{#if !open}<small>{castSummary(draft, $_)}</small>{/if}
			</span>
		</button>
		{#if draft.alwaysActive}<Badge tone="accent">{$_("cast.alwaysBadge")}</Badge>{/if}
		{#if !open}<IconButton label={$_("cast.deleteAria", { values: { name: draft.name } })} size="sm" onclick={remove}><Trash2 /></IconButton>{/if}
	</div>
	{#if open}
		<div class="body">
			<div class="row">
				<button type="button" class="avatar" title={$_("cast.avatarPick")} aria-label={$_("cast.avatarPick")} onclick={() => (avatarOpen = true)}>
					<Avatar name={draft.name} src={fileSrc(draft.avatar)} color={draft.color} size={56} {fit} />
					<span class="cam"><ImagePlus /></span>
				</button>
				<AvatarEditorDialog open={avatarOpen} name={draft.name} path={draft.avatar} color={draft.color} {fit} extraTabs={assetTabs} onclose={() => (avatarOpen = false)} onsave={saveAvatar} />
				<Field label={$_("cast.nameField")} hint={$_("cast.nameHint")} required>
					<Input bind:value={draft.name} maxlength={24} invalid={!valid} onfocus={() => (nameBefore = draft.name.trim())} onchange={() => void renameAssets()} />
				</Field>
			</div>
			<Field label={$_("cast.descField")} hint={$_("cast.descHint")}>
				<Textarea bind:value={draft.description} rows={3} autosize maxRows={14} />
			</Field>
			{#if here}<Switch bind:checked={draft.enabled} label={$_("cast.enabledInCharacter")} />{/if}
			<Switch bind:checked={draft.alwaysActive} label={$_("cast.alwaysLabel")} description={$_("cast.alwaysDesc")} />
			{#if !draft.alwaysActive}
				<Field label={$_("cast.keysField")} hint={$_("cast.keysHint")}>
					<TagInput bind:value={draft.keys} placeholder={draft.name} label={$_("cast.keysAddAria")} />
				</Field>
			{/if}
			<Field label={$_("cast.aliasesField")} hint={$_("cast.aliasesHint")}>
				<TagInput bind:value={draft.aliases} placeholder="Yuna" label={$_("cast.aliasesAddAria")} />
			</Field>
			<Field label={$_("cast.colorField")}><ColorPicker bind:value={() => draft.color ?? "", (v) => (draft.color = v || null)} /></Field>
			<Field label={$_("cast.imagesField")} hint={$_("cast.imagesHint", { values: { name: draft.name || $_("cast.unnamed") } })}>
				{#if assets.length}
					<ul class="assets">
						{#each assets as a (a.id)}
							<li title={a.key}><img src={imageSrc(a)} alt={a.key} loading="lazy" /><small>{splitPerson(a.key, people([draft.name, ...draft.aliases]))?.emotion || $_("cast.emotionDefault")}</small></li>
						{/each}
					</ul>
				{:else}
					<p class="no-assets">{$_("cast.noAssets")}</p>
				{/if}
			</Field>
			<div class="foot">
				<span class="status" class:warn={!valid || failed}>{status}</span>
				<IconButton label={$_("common.delete")} size="sm" onclick={remove}><Trash2 /></IconButton>
			</div>
		</div>
	{/if}
</li>

<style>
	.assets {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.assets li {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 2px;
		width: 56px;
	}
	.assets img {
		width: 56px;
		height: 56px;
		object-fit: cover;
		border-radius: var(--radius-sm);
	}
	.assets small {
		max-width: 100%;
		overflow: hidden;
		color: var(--text-muted);
		font-size: var(--text-xs);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.no-assets {
		margin: 0;
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.member {
		list-style: none;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.member.open {
		border-color: var(--border-strong);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
	}
	.toggle {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		padding: 2px 0;
		border: none;
		background: transparent;
		text-align: left;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.toggle > :global(svg) {
		flex: none;
		width: 15px;
		height: 15px;
		color: var(--text-muted);
	}
	.t {
		display: flex;
		flex-direction: column;
		min-width: 0;
		line-height: 1.35;
	}
	.t b {
		font-size: var(--text-sm);
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.t small {
		font-size: var(--text-xs);
		color: var(--text-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.off .t b {
		color: var(--text-faint);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-3) var(--space-3);
		border-top: 1px solid var(--border);
	}
	.row {
		display: flex;
		gap: var(--space-3);
		align-items: flex-start;
	}
	.row > :global(:last-child) {
		flex: 1;
		min-width: 0;
	}
	.avatar {
		position: relative;
		display: grid;
		flex: none;
		padding: 0;
		border: none;
		border-radius: 50%;
		background: none;
		cursor: pointer;
	}
	.cam {
		position: absolute;
		right: -2px;
		bottom: -2px;
		display: grid;
		place-items: center;
		width: 22px;
		height: 22px;
		border-radius: 50%;
		background: var(--surface-2);
		box-shadow: 0 0 0 1px var(--border);
		color: var(--text-muted);
	}
	.cam :global(svg) {
		width: 13px;
		height: 13px;
	}
	.foot {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.status {
		margin-right: auto;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.status.warn {
		color: var(--warning, #c98a1b);
	}
</style>
