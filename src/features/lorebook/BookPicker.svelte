<script lang="ts">
	import { _ } from "svelte-i18n";
	// 로어북 여러 권 고르기: 고른 책은 칩(× 로 빼기), '+'로 더 넣기
	import { BookOpen, Plus, X } from "@lucide/svelte";
	import { ContextMenu, type MenuItem } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { lorebook } from "./lorebook.svelte";

	let { value, onchange, label, empty }: { value: string[]; onchange: (ids: string[]) => void; label: string; empty?: string } = $props();
	const effectiveEmpty = $derived(empty ?? $_("extraTools.bookEmpty"));

	// 모르는 책이 붙어 있으면(다른 곳에서 새로 생김, 예: 캐릭터 카드 가져오기) 목록을 다시 받음
	let reloaded = false;
	$effect(() => {
		if (!lorebook.loaded) return void lorebook.load();
		if (!reloaded && value.some((id) => !lorebook.book(id))) {
			reloaded = true;
			void lorebook.load();
		}
	});

	const picked = $derived(value.map((id) => lorebook.book(id)).filter((b) => !!b));
	let menu = $state<{ x: number; y: number } | null>(null);
	const items = $derived.by((): MenuItem[] => {
		const rest = lorebook.books.filter((b) => !value.includes(b.id));
		const list: MenuItem[] = rest.map((b) => ({ label: b.name, icon: BookOpen, onselect: () => onchange([...value, b.id]) }));
		list.push({ label: $_("extraTools.bookNewMenu"), icon: Plus, separator: list.length > 0, onselect: () => nav.go({ page: "lorebook" }) });
		return list;
	});
	function openMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.left, y: r.bottom + 4 };
	}
</script>

<div class="picker" role="group" aria-label={label}>
	{#each picked as b, i (i)}
		<span class="chip">
			<button class="name" title={$_("extraTools.bookOpenTitle", { values: { name: b.name } })} onclick={() => nav.go({ page: "lorebook", bookId: b.id })}>{b.name}</button>
			<button class="x" aria-label={$_("extraTools.bookRemoveAria", { values: { name: b.name } })} onclick={() => onchange(value.filter((id) => id !== b.id))}><X /></button>
		</span>
	{:else}
		<button type="button" class="empty" aria-haspopup="menu" onclick={openMenu}>{effectiveEmpty}</button>
	{/each}
	<button type="button" class="add" aria-label={$_("extraTools.bookAddAria", { values: { label } })} aria-haspopup="menu" onclick={openMenu}><Plus /></button>
</div>
<ContextMenu at={menu} label={$_("extraTools.bookAddMenuAria")} {items} sheet onclose={() => (menu = null)} />

<style>
	.picker {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
		min-height: 32px;
		padding: 3px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.chip {
		display: inline-flex;
		align-items: center;
		max-width: 100%;
		border-radius: var(--radius-sm);
		background: var(--accent-soft);
		color: var(--accent-text);
		font-size: var(--text-sm);
	}
	.chip button {
		border: none;
		background: transparent;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.name {
		padding: 2px 2px 2px 8px;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.name:hover {
		text-decoration: underline;
	}
	.x {
		display: grid;
		place-items: center;
		width: 20px;
		height: 22px;
		padding: 0;
	}
	.x :global(svg),
	.add :global(svg) {
		width: 13px;
		height: 13px;
	}
	.empty {
		flex: 1;
		padding: 0 6px;
		border: none;
		background: transparent;
		font: inherit;
		font-size: var(--text-sm);
		color: var(--text-faint);
		text-align: left;
		cursor: pointer;
	}
	.add {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		margin-left: auto;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}
	.add:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	@media (max-width: 900px) {
		.picker {
			min-height: 40px;
			padding: 5px 6px;
			gap: 6px;
		}
		.name {
			padding: 4px 4px 4px 10px;
		}
		.x {
			width: 28px;
			height: 28px;
		}
		.add {
			width: 32px;
			height: 32px;
		}
		.x :global(svg),
		.add :global(svg) {
			width: 15px;
			height: 15px;
		}
	}
</style>
