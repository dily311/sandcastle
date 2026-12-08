<script lang="ts">
	// 대화방 패널의 폰 탭: 이 대화방의 페르소나가 들고 있는 폰.
	// 연락처 = 대화방 캐릭터 + 더한 캐릭터 + 커스텀 연락처. 연락처를 누르면 그 대화방이 패널을 꽉 채워 열린다
	import { _ } from "svelte-i18n";
	import { BookOpen, Pencil, Plus, Trash2, UserPlus, UserRoundPlus } from "@lucide/svelte";
	import { Avatar, Button, ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { library, lastAt, type Conversation } from "$features/character/library.svelte";
	import PhoneRoom from "./PhoneRoom.svelte";
	import PhoneCustomContactDialog from "./PhoneCustomContactDialog.svelte";
	import PhoneEntryImportDialog from "./PhoneEntryImportDialog.svelte";
	import PhoneCharacterPickDialog from "./PhoneCharacterPickDialog.svelte";
	import { chatPhone, customLook, hostedOwner, type Look, type PhoneCustomContact } from "./chatPhone.svelte";
	import { lookup } from "./phone.svelte";

	let { conv }: { conv: Conversation } = $props();

	const hostId = $derived(conv.id);
	$effect(() => {
		void chatPhone.load(hostId);
	});

	let room = $state<Conversation | null>(null);
	// 다른 대화방의 폰 대화가 열린 채 남지 않게 (같은 컴포넌트가 다시 쓰일 때 대비)
	$effect(() => {
		if (room && room.hostConversationId !== hostId) room = null;
	});
	let editing = $state<PhoneCustomContact | "new" | null>(null);
	let importing = $state(false);
	let picking = $state(false);
	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[] } | null>(null);

	const owner = $derived(hostedOwner(conv));
	type Row = { look: Look; removable: "character" | "custom" | null; custom?: PhoneCustomContact };
	const rows = $derived.by(() => {
		const out: Row[] = [];
		const seen = new Set<string>();
		const add = (id: string | null | undefined, removable: Row["removable"]) => {
			const c = lookup(id ? { kind: "character", id } : null);
			if (!c || seen.has(c.id)) return;
			seen.add(c.id);
			out.push({ look: { ...c, kind: "character" }, removable });
		};
		add(conv.characterId, null);
		for (const c of chatPhone.characters) add(c.characterId, "character");
		for (const c of chatPhone.custom) out.push({ look: customLook(c), removable: "custom", custom: c });
		return out;
	});

	/** 연락처와의 대화방 (있으면): 미리보기·최근 순 정렬용 */
	function chatOf(l: Look): Conversation | undefined {
		return chatPhone.chats(hostId).find((c) => {
			const m = (c.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			return l.kind === "custom" ? m?.kind === "custom" && m.id === l.id : !m && c.characterId === l.id;
		});
	}

	async function openRow(r: Row) {
		if (r.look.kind === "persona") return;
		room = await chatPhone.open(hostId, r.look.kind, r.look.id);
	}

	function addMenu(e: MouseEvent) {
		const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = {
			at: { x: b.right, y: b.bottom + 4, align: "end" },
			items: [
				{ label: $_("chatPhone.addCharacter"), icon: UserPlus, onselect: () => (picking = true) },
				{ label: $_("chatPhone.newContact"), icon: UserRoundPlus, onselect: () => (editing = "new") },
				{ label: $_("chatPhone.fromLorebook"), icon: BookOpen, onselect: () => (importing = true) },
			],
		};
	}

	function rowMenu(e: MouseEvent, r: Row) {
		e.preventDefault();
		if (!r.removable) return;
		const items: MenuItem[] = [];
		if (r.custom) {
			const c = r.custom;
			items.push({ label: $_("chatPhone.editContact"), icon: Pencil, onselect: () => (editing = c) });
		}
		items.push({ label: $_("chatPhone.removeContact"), icon: Trash2, danger: true, onselect: () => void remove(r) });
		menu = { at: { x: e.clientX, y: e.clientY }, items };
	}

	async function remove(r: Row) {
		if (r.removable === "custom") {
			const ok = await confirmAction({ title: $_("chatPhone.removeCustomTitle", { values: { name: r.look.name } }), message: $_("chatPhone.removeCustomBody"), confirmLabel: $_("common.delete"), danger: true });
			if (ok) await chatPhone.removeCustom(r.look.id);
		} else if (r.removable === "character") {
			await chatPhone.removeCharacter(hostId, r.look.id);
		}
	}
	const preview = (c: Conversation | undefined) => (c ? new Date(lastAt(c)).toLocaleDateString() : "");
</script>

<div class="chat-phone sc-chat-phone">
	{#if room}
		{#key room.id}
			<PhoneRoom conv={room} embedded onback={() => (room = null)} />
		{/key}
	{:else}
		<header>
			<div class="owner">
				<Avatar name={owner?.name ?? "?"} src={fileSrc(owner?.avatar)} fit={owner?.avatarFit} color={owner?.color ?? undefined} size={28} />
				<b>{$_("chatPhone.ownerPhone", { values: { name: owner?.name ?? $_("phoneUi.meFallback") } })}</b>
			</div>
			<IconButton label={$_("chatPhone.addAria")} size="sm" onclick={addMenu}><Plus /></IconButton>
		</header>
		<p class="hint">{$_("chatPhone.hint")}</p>
		<div class="scroll">
			<ul class="contacts">
				{#each rows as r (`${r.look.kind}:${r.look.id}`)}
					{@const c = chatOf(r.look)}
					<li>
						<button class="row" onclick={() => void openRow(r)} oncontextmenu={(e) => rowMenu(e, r)}>
							<Avatar name={r.look.name} src={fileSrc(r.look.avatar)} fit={r.look.avatarFit} color={r.look.color ?? undefined} size={40} />
							<span class="text">
								<b>{r.look.name}</b>
								<span class="sub">{r.custom?.status || (r.look.kind === "custom" ? r.look.description : "") || (c ? "" : $_("chatPhone.noChatYet"))}</span>
							</span>
							{#if c}<span class="when">{preview(c)}</span>{/if}
						</button>
					</li>
				{/each}
			</ul>
			{#if !chatPhone.custom.length && !chatPhone.characters.length}
				<div class="empty">
					<Button size="sm" variant="ghost" onclick={() => (importing = true)}><BookOpen /> {$_("chatPhone.fromLorebook")}</Button>
				</div>
			{/if}
		</div>
	{/if}
</div>

{#if menu}
	<ContextMenu at={menu.at} items={menu.items} onclose={() => (menu = null)} />
{/if}
{#if editing}
	<PhoneCustomContactDialog hostId={hostId} contact={editing === "new" ? null : editing} onclose={() => (editing = null)} />
{/if}
{#if importing}
	<PhoneEntryImportDialog {conv} onclose={() => (importing = false)} />
{/if}
{#if picking}
	<PhoneCharacterPickDialog exclude={rows.filter((r) => r.look.kind === "character").map((r) => r.look.id)} onpick={(id) => void chatPhone.addCharacter(hostId, id)} onclose={() => (picking = false)} />
{/if}

<style>
	.chat-phone {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-height: 0;
		overflow: hidden;
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-4) var(--space-2);
	}
	.owner {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
	}
	.owner b {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.hint {
		margin: 0;
		padding: 0 var(--space-4) var(--space-2);
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.scroll {
		flex: 1;
		min-height: 0;
		overflow: auto;
	}
	.contacts {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		width: 100%;
		padding: var(--space-2) var(--space-4);
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.row:hover {
		background: var(--surface-hover);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.sub {
		overflow: hidden;
		color: var(--text-muted);
		font-size: var(--text-sm);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.when {
		flex: none;
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.empty {
		display: flex;
		justify-content: center;
		padding: var(--space-3);
	}
</style>
