<script lang="ts">
import { cn } from "$/lib/utils/cn";
import type { Snippet } from "svelte";

	interface Props {
		label: string;
		desc?: string;
		class?: string;
		nowrap?: boolean;
		/** 조작 요소를 아래로 내림 (긴 입력칸) */
		stacked?: boolean;
		children?: Snippet;
	}
	let { label, desc, stacked = false, nowrap=false, class: className, children }: Props = $props();
</script>

<div class={cn("row", className)} class:nowrap class:stacked>
	<div class="row-inner">
		<div class="txt"><b>{label}</b>{#if desc}<span>{desc}</span>{/if}</div>
		{#if children}<div class="ctl">{@render children()}</div>{/if}
	</div>
</div>

<style>
	.row {
		width: 100%;
		min-width: 0;
		padding: var(--space-4) 0;
		container-type: inline-size;
		container-name: settings-row;
		/* 넘치는 건 자르되, 오른쪽 끝 스위치·버튼의 포커스 테두리는 잘리지 않게 (M50-8) */
		overflow: clip;
		overflow-clip-margin: 6px;
	}
	.row + :global(.row) {
		border-top: 1px solid var(--border);
	}
	.row-inner {
		display: flex;
		flex-direction: row;
		flex-wrap: nowrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3) var(--space-6);
		width: 100%;
		min-width: 0;
	}
	.row.stacked .row-inner {
		flex-direction: column;
		align-items: stretch;
		gap: var(--space-3);
	}
	.txt {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.txt b {
		font-weight: 600;
	}
	.txt span {
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.ctl {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: var(--space-2);
		flex: 0 1 auto;
		min-width: 0;
		max-width: 60%;
		flex-wrap: nowrap;
	}
	.ctl > :global(*) {
		max-width: 100%;
		min-width: 0;
	}
	.row.stacked .ctl {
		max-width: 100%;
		width: 100%;
		flex-direction: column;
		align-items: stretch;
	}
	.ctl > :global(.select) {
		min-width: min(160px, 100%);
	}

	@container settings-row (max-width: 600px) {
		.row:not(.stacked):not(.nowrap):not(:has(.ctl [role="switch"])) .row-inner {
			flex-direction: column;
			align-items: stretch;
			gap: var(--space-2);
		}
		.row:not(.stacked):not(.nowrap):not(:has(.ctl [role="switch"])) .ctl {
			max-width: 100%;
			width: 100%;
			justify-content: flex-start;
			flex-wrap: wrap;
		}
		.row:not(.stacked):is(.nowrap, :has(.ctl [role="switch"])) .ctl {
			flex-shrink: 0;
			max-width: none;
		}
	}
</style>
