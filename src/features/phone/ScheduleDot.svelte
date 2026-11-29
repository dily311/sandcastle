<script lang="ts">
	// 지금 하는 일 + 바쁨 색 원 (5-A-3, ADR-036 ③): 빨강 80~100 · 주황 50~79 · 초록 1~49 · 회색 자는 중.
	// 색만으로 알리지 않게 화면 읽기에는 바쁨 정도를 글로. 스케줄이 없거나 기능이 꺼져 있으면 아무것도 그리지 않는다.
	import { _ } from "svelte-i18n";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { phoneSchedule } from "./schedule.svelte";

	let { characterId, compact = false }: { characterId: string | null | undefined; compact?: boolean } = $props();

	const st = $derived(plugins.on("proactive") && characterId ? phoneSchedule.statuses[characterId] : null);
	const label = $derived(st ? st.activity || (st.sleep ? $_("phoneSchedule.sleeping") : $_("phoneSchedule.free")) : "");
</script>

{#if st}
	<span class="sched sc-phone-schedule" class:compact data-band={st.band} title={label}>
		<i aria-hidden="true"></i>
		<span class="sr-only">{$_(`phoneSchedule.band.${st.band}`)}:</span>
		<span class="txt">{label}</span>
	</span>
{/if}

<style>
	.sched {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.txt {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	i {
		flex: none;
		width: 8px;
		height: 8px;
		border-radius: 999px;
		background: var(--text-faint);
	}
	[data-band="busy"] i {
		background: var(--danger);
	}
	[data-band="medium"] i {
		background: var(--warning);
	}
	[data-band="free"] i {
		background: var(--success);
	}
	[data-band="sleep"] i {
		background: var(--text-faint);
	}
	.compact .txt {
		max-width: 12em;
	}
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
	}
</style>
