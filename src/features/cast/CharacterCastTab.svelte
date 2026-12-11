<script lang="ts">
	import { avatarColor } from "$shared/ui/avatarColor";
	// 캐릭터 페이지 "출연진" 탭 (M48-9, M50-6): 캐릭터 목록 같은 카드, 컨텍스트 메뉴(편집·온오프·캐릭터로 전환·삭제), 추가/가져오기
	import { _ } from "svelte-i18n";
	import { BookOpen, Calendar, Ellipsis, Pencil, Plus, Power, Sparkles, Trash2, UserPlus, UserRoundPlus } from "@lucide/svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import ScheduleDot from "$features/phone/ScheduleDot.svelte";
	import ScheduleEditor from "$features/phone/ScheduleEditor.svelte";
	import CastScheduleBatchDialog from "$features/phone/CastScheduleBatchDialog.svelte";
	import { phoneSchedule, scheduleKey } from "$features/phone/schedule.svelte";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { Avatar, Badge, Button, ContextMenu, Dialog, IconButton, ItemCard, SplitButton, type MenuItem } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";
	import { namesOf, splitPerson } from "$features/character/castLook";
	import { castStore } from "$features/character/castStore.svelte";
	import PhoneCharacterPickDialog from "$features/phone/PhoneCharacterPickDialog.svelte";
	import CastImportDialog from "./CastImportDialog.svelte";
	import CastMemberItem from "./CastMemberItem.svelte";
	import { castEditor, castFit, isValidName } from "./cast.svelte";

	let { characterId, members, onchange }: { characterId: string; members: CastMember[]; onchange: () => void } = $props();
	const src = { source: "cast" };
	let picking = $state(false);
	let importing = $state(false);
	let busy = $state<string | null>(null);
	/** 편집 창에 연 출연진 id */
	let editing = $state<string | null>(null);
	const edited = $derived(editing ? members.find((m) => m.id === editing) : undefined);
	/** 일과 편집 창에 연 출연진 */
	let scheduleTarget = $state<CastMember | null>(null);
	let scheduleOpen = $state(false);
	let batchScheduleOpen = $state(false);
	const batchMembers = $derived(
		members
			.filter((m) => m.enabled)
			.map((m) => ({ id: m.id, name: m.name, avatar: m.avatar, fit: castFit(m.avatarFit), color: m.color })),
	);
	let cardMenu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[]; label: string } | null>(null);

	$effect(() => {
		if (!library.images[characterId]) void library.loadImages(characterId);
	});
	$effect(() => {
		if (!plugins.on("schedule")) return;
		const keys = members.map((m) => scheduleKey("cast", m.id)).filter((k): k is string => !!k);
		if (!keys.length) return;
		return phoneSchedule.track(keys);
	});
	/** 이 사람의 그림 (주인 캐릭터 에셋 중 `이름_감정`, 별칭 포함) */
	function assetsOf(m: CastMember) {
		const people = [[library.character(characterId)?.name ?? ""], namesOf(m)];
		return (library.images[characterId] ?? []).filter((a) => a.enabled && splitPerson(a.key, people)?.index === 1);
	}
	async function addMember() {
		const raw = await promptText({
			title: $_("cast.addTitle"),
			input: { value: "", placeholder: $_("cast.newPlaceholder") },
			confirmLabel: $_("cast.add"),
		});
		const name = raw?.trim() ?? "";
		if (!name) return;
		if (!isValidName(name)) {
			toasts.error($_("cast.statusInvalid"));
			return;
		}
		const m = await castEditor.create({ characterId }, name);
		onchange();
		editing = m.id;
	}
	async function toggleEnabled(m: CastMember) {
		busy = m.id;
		try {
			await castEditor.save({ ...m, enabled: !m.enabled });
			onchange();
		} finally {
			busy = null;
		}
	}
	async function removeMember(m: CastMember) {
		const n = await castEditor.phoneChats(m.id);
		const msg = n ? $_("cast.deletePhoneChats", { values: { name: m.name, count: n } }) : $_("cast.deleteMsg", { values: { name: m.name } });
		if (!(await confirmAction({ title: $_("cast.deleteTitle"), message: msg, confirmLabel: $_("common.delete"), danger: true }))) return;
		if (editing === m.id) editing = null;
		await castEditor.remove(m.id);
		onchange();
	}
	async function toCharacter(m: CastMember) {
		busy = m.id;
		try {
			const ch = await call(commands.copyCastToCharacter(m.id), src);
			await library.load();
			toasts.show({ tone: "success", message: $_("cast.copiedToCharacter", { values: { name: ch.name } }), action: { label: $_("cast.openCharacter"), run: () => nav.go({ page: "character", charId: ch.id }) } });
		} finally {
			busy = null;
		}
	}
	async function fromCharacter(id: string) {
		const m = await call(commands.copyCharacterToCast(id, characterId), src);
		await library.loadImages(characterId);
		castStore.forget();
		onchange();
		toasts.success($_("cast.copiedToCast", { values: { name: m.name } }));
	}
	function openMenu(e: MouseEvent, m: CastMember) {
		e.preventDefault();
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		cardMenu = {
			at: e.type === "contextmenu" ? { x: e.clientX, y: e.clientY } : { x: r.right, y: r.bottom + 4, align: "end" },
			label: $_("cast.itemMenuAria", { values: { name: m.name } }),
			items: [
				{ label: $_("common.edit"), icon: Pencil, onselect: () => (editing = m.id) },
				...(plugins.on("schedule")
					? [
							{
								label: $_("phoneSchedule.editBtn"),
								icon: Calendar,
								onselect: () => {
									scheduleTarget = m;
									scheduleOpen = true;
								},
							},
						]
					: []),
				{ label: m.enabled ? $_("cast.turnOff") : $_("cast.turnOn"), icon: Power, disabled: busy === m.id, onselect: () => void toggleEnabled(m) },
				{ label: $_("cast.toCharacter"), icon: UserRoundPlus, disabled: busy === m.id, onselect: () => void toCharacter(m) },
				{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void removeMember(m) },
			],
		};
	}
</script>

<div class="cast-tab">
	<div class="bar">
		{#if plugins.on("schedule") && batchMembers.length > 0}
			<Button size="sm" variant="secondary" onclick={() => (batchScheduleOpen = true)}>
				{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSchedule.batchBtn")}
			</Button>
		{/if}
		<SplitButton
			size="sm"
			label={$_("cast.add")}
			icon={Plus}
			onclick={() => void addMember()}
			menuLabel={$_("common.import")}
			items={[
				{ label: $_("cast.fromCharacter"), icon: UserPlus, onselect: () => (picking = true) },
				{ label: $_("cast.importOpen"), icon: BookOpen, onselect: () => (importing = true) },
			]}
		/>
	</div>
	<!-- 캐릭터 목록과 같은 카드 (M50-6): 누르면 편집, … 또는 우클릭으로 컨텍스트 메뉴(모바일은 바텀시트) -->
	<div class="grid">
		{#each members as m (m.id)}
			{@const pics = assetsOf(m)}
			{@const fit = castFit(m.avatarFit)}
			<ItemCard
				title={m.name}
				desc={m.description || null}
				image={fileSrc(m.avatar)}
				ratio="3 / 4"
				imagePosition={m.avatar && fit ? `${fit.x ?? 50}% ${fit.y ?? 50}%` : undefined}
				tint={avatarColor(m.name, m.color)}
				onclick={() => (editing = m.id)}
				oncontextmenu={(e) => openMenu(e, m)}
			>
				{#snippet fallback()}
					<Avatar name={m.name} color={m.color} size={80} />
				{/snippet}
				{#snippet menu()}
					<IconButton size="sm" label={$_("cast.itemMenuAria", { values: { name: m.name } })} onclick={(e) => openMenu(e, m)}><Ellipsis /></IconButton>
				{/snippet}
				{#snippet badges()}
					{#if !m.enabled}<Badge>{$_("cast.offBadge")}</Badge>{/if}
					{#if pics.length}<Badge>{$_("cast.picsBadge", { values: { count: pics.length } })}</Badge>{/if}
					<ScheduleDot characterId={scheduleKey("cast", m.id)} compact />
				{/snippet}
			</ItemCard>
		{/each}
	</div>
</div>

{#if cardMenu}
	<ContextMenu at={cardMenu.at} items={cardMenu.items} label={cardMenu.label} sheet onclose={() => (cardMenu = null)} />
{/if}

{#if edited}
	<Dialog open title={edited.name} size="lg" onclose={() => (editing = null)}>
		<ul class="edit-one">
			<CastMemberItem member={edited} open ontoggle={() => (editing = null)} {onchange} />
		</ul>
		{#snippet footer()}
			<Button variant="secondary" disabled={busy === edited.id} onclick={() => void toCharacter(edited)}>{#snippet icon()}<UserRoundPlus />{/snippet}{$_("cast.toCharacter")}</Button>
			<Button onclick={() => (editing = null)}>{$_("common.close")}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if picking}
	<PhoneCharacterPickDialog title={$_("cast.fromCharacter")} exclude={[characterId]} onpick={(id) => void fromCharacter(id)} onclose={() => (picking = false)} />
{/if}

<CastImportDialog bind:open={importing} owner={{ characterId }} ondone={onchange} />

{#if plugins.on("schedule") && scheduleTarget}
	{@const sKey = scheduleKey("cast", scheduleTarget.id)!}
	<ScheduleEditor
		bind:open={scheduleOpen}
		characterId={sKey}
		subjectName={scheduleTarget.name}
		onsaved={() => void phoneSchedule.refresh([sKey])}
	/>
{/if}
{#if plugins.on("schedule") && batchMembers.length > 0}
	<CastScheduleBatchDialog bind:open={batchScheduleOpen} {characterId} members={batchMembers} />
{/if}

<style>
	.cast-tab {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin-top: var(--space-3);
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-2);
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(180px, 45%), 1fr));
		gap: var(--space-3);
	}
	.edit-one {
		margin: 0;
		padding: 0;
		list-style: none;
	}
</style>
