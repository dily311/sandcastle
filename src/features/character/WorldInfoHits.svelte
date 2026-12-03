<script lang="ts">
	// 켜진 로어북 항목과 이유 (5-O-2, ADR-041 ②): 보낸 프롬프트 창의 월드인포 항목, 컨텍스트 탭 "마지막 응답에 켜진 로어북"
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import type { WorldInfoHit } from "$ipc/bindings";
	import { lorebook } from "$features/lorebook/lorebook.svelte";

	let { entries }: { entries: WorldInfoHit[] } = $props();
	onMount(() => {
		if (!lorebook.loaded) void lorebook.load();
	});
	const why = (h: WorldInfoHit) =>
		h.reason === "constant" ? $_("chatExtra.wiHits.constant") : $_(h.reason === "recursive" ? "chatExtra.wiHits.recursive" : "chatExtra.wiHits.keyword", { values: { key: h.key ?? "" } });
</script>

<ul class="hits sc-wi-hits">
	{#each entries as h (h.entryId)}
		<li>
			<span class="book">{lorebook.book(h.bookId)?.name ?? ""}</span>
			<b>{h.title || $_("chatExtra.lorebookExtra.untitledEntry")}</b>
			<span class="why" data-reason={h.reason}>{why(h)}</span>
		</li>
	{/each}
</ul>

<style>
	.hits {
		margin: 0;
		padding: 0;
		list-style: none;
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-size: var(--text-xs);
	}
	li {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: var(--space-2);
	}
	.book {
		color: var(--text-faint);
	}
	.why {
		color: var(--text-muted);
	}
	.why[data-reason="constant"] {
		color: var(--accent);
	}
</style>
