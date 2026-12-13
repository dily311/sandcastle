<script lang="ts">
	import { _ } from "svelte-i18n";
	import { BookOpen, Plus } from "@lucide/svelte";
	import { Button, Input } from "$shared/ui";
	import type { CastMember } from "./types";
	import CastMemberItem from "./CastMemberItem.svelte";
	import CastImportDialog from "./CastImportDialog.svelte";
	import { castEditor, isValidName } from "./cast.svelte";

	interface Props {
		owner: { characterId?: string; conversationId?: string };
		members: CastMember[];
		onchange: () => void;
		autoImport?: boolean;
	}
	let { owner, members, onchange, autoImport = false }: Props = $props();

	let openId = $state<string | null>(null);
	let newName = $state("");
	let adding = $state(false);
	// svelte-ignore state_referenced_locally
	let importing = $state(autoImport);

	async function add() {
		const name = newName.trim();
		if (!isValidName(name) || adding) return;
		adding = true;
		try {
			const m = await castEditor.create(owner, name);
			newName = "";
			openId = m.id;
			onchange();
		} finally {
			adding = false;
		}
	}
</script>

<div class="cast-list sc-cast-list">
	{#if members.length}
		<ul>
			{#each members as m (m.id)}
				<CastMemberItem member={m} open={openId === m.id} ontoggle={() => (openId = openId === m.id ? null : m.id)} {onchange} />
			{/each}
		</ul>
	{/if}
	<form
		class="add"
		onsubmit={(e) => {
			e.preventDefault();
			void add();
		}}
	>
		<Input bind:value={newName} placeholder={$_("cast.newPlaceholder")} aria-label={$_("cast.newAria")} maxlength={24} invalid={!!newName.trim() && !isValidName(newName)} />
		<Button type="submit" size="sm" loading={adding} disabled={!isValidName(newName)}>{#snippet icon()}<Plus />{/snippet}{$_("cast.add")}</Button>
	</form>
	<Button size="sm" variant="ghost" onclick={() => (importing = true)}>{#snippet icon()}<BookOpen />{/snippet}{$_("cast.importOpen")}</Button>
	<CastImportDialog bind:open={importing} {owner} ondone={onchange} />
</div>

<style>
	.cast-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
	}
	.cast-list > :global(button) {
		align-self: flex-start;
	}
	.add {
		display: flex;
		gap: var(--space-2);
	}
	.add > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
</style>
