<script lang="ts">
	// 출연진 한 명 (M46): 접힌 줄(켜기·프사·이름·요약) + 펼치면 편집. 고치면 잠시 뒤 저절로 저장 (로어북 항목과 같은 방식)
	import { _ } from "svelte-i18n";
	import { ChevronDown, ChevronRight, ImagePlus, Trash2, X } from "@lucide/svelte";
	import { Avatar, Badge, ColorPicker, Field, IconButton, Input, Switch, TagInput, Textarea } from "$shared/ui";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import CastImages from "./CastImages.svelte";
	import { castEditor, castSummary, isValidName } from "./cast.svelte";

	interface Props {
		member: CastMember;
		open?: boolean;
		ontoggle: () => void;
		/** 저장·삭제 뒤 (목록 다시 읽기) */
		onchange?: () => void;
	}
	let { member, open = false, ontoggle, onchange }: Props = $props();

	// svelte-ignore state_referenced_locally
	let draft = $state<CastMember>(structuredClone($state.snapshot(member)));
	// svelte-ignore state_referenced_locally
	let saved = $state(JSON.stringify(member));
	let saving = $state(false);
	let failed = $state(false);

	// 바깥에서 같은 출연진이 바뀌면 따라감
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
		try {
			const r = await castEditor.save($state.snapshot(draft) as CastMember);
			saved = JSON.stringify(r);
			draft = structuredClone(r);
			onchange?.();
		} catch {
			failed = true;
		} finally {
			saving = false;
		}
	}
	async function pickAvatar() {
		const [path] = await pickFiles([IMAGE_FILES], false);
		if (path) draft.avatar = path;
	}
	async function remove() {
		const ok = await confirmAction({ title: $_("cast.deleteTitle"), message: $_("cast.deleteMsg", { values: { name: draft.name } }), confirmLabel: $_("common.delete"), danger: true });
		if (!ok) return;
		await castEditor.remove(draft.id);
		onchange?.();
	}
	const status = $derived(saving ? $_("cast.statusSaving") : failed ? $_("cast.statusFailed") : !valid ? $_("cast.statusInvalid") : dirty ? $_("cast.statusEditing") : $_("cast.statusSaved"));
</script>

<li class="member" class:open class:off={!draft.enabled}>
	<div class="head">
		<Switch bind:checked={draft.enabled} label={$_("cast.enableAria", { values: { name: draft.name } })} hideLabel />
		<button class="toggle" aria-expanded={open} onclick={ontoggle}>
			{#if open}<ChevronDown />{:else}<ChevronRight />{/if}
			<Avatar name={draft.name} src={fileSrc(draft.avatar)} color={draft.color} size={28} />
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
				<div class="avatar">
					<Avatar name={draft.name} src={fileSrc(draft.avatar)} color={draft.color} size={56} />
					<div class="avatar-btns">
						<IconButton label={$_("cast.avatarPick")} size="sm" onclick={pickAvatar}><ImagePlus /></IconButton>
						{#if draft.avatar}<IconButton label={$_("cast.avatarClear")} size="sm" onclick={() => (draft.avatar = null)}><X /></IconButton>{/if}
					</div>
				</div>
				<Field label={$_("cast.nameField")} hint={$_("cast.nameHint")} required>
					<Input bind:value={draft.name} maxlength={24} invalid={!valid} />
				</Field>
			</div>
			<Field label={$_("cast.descField")} hint={$_("cast.descHint")}>
				<Textarea bind:value={draft.description} rows={3} autosize maxRows={14} />
			</Field>
			<Switch bind:checked={draft.alwaysActive} label={$_("cast.alwaysLabel")} description={$_("cast.alwaysDesc")} />
			{#if !draft.alwaysActive}
				<Field label={$_("cast.keysField")} hint={$_("cast.keysHint")}>
					<TagInput bind:value={draft.keys} placeholder={draft.name} label={$_("cast.keysAddAria")} />
				</Field>
			{/if}
			<Field label={$_("cast.colorField")}><ColorPicker bind:value={() => draft.color ?? "", (v) => (draft.color = v || null)} /></Field>
			<Field label={$_("cast.imagesField")} hint={$_("cast.imagesHint")}>
				<CastImages memberId={draft.id} />
			</Field>
			<div class="foot">
				<span class="status" class:warn={!valid || failed}>{status}</span>
				<IconButton label={$_("common.delete")} size="sm" onclick={remove}><Trash2 /></IconButton>
			</div>
		</div>
	{/if}
</li>

<style>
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
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-1);
	}
	.avatar-btns {
		display: flex;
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
