<script lang="ts">
	// 부가 설명(hint)은 라벨 옆 ? 툴팁으로 (M48-5: 화면에 늘 떠 있는 설명 줄이기)
	import type { Snippet } from "svelte";
	import HelpTip from "./HelpTip.svelte";

	interface Props {
		label: string;
		/** 입력 요소의 id (label for) */
		for?: string;
		hint?: string;
		error?: string | null;
		required?: boolean;
		/** 오른쪽 끝 보조 영역 (글자 수 등) */
		aside?: Snippet;
		children: Snippet;
	}
	let { label, for: htmlFor, hint, error, required = false, aside, children }: Props = $props();
</script>

<div class="field" class:invalid={!!error}>
	<div class="head">
		<span class="lbl">
			<label for={htmlFor}>
			{label}
				{#if required}<span class="req" aria-hidden="true">*</span>{/if}
			</label>
			{#if hint && !error}<HelpTip text={hint} {label} />{/if}
		</span>
		{#if aside}<span class="aside">{@render aside()}</span>{/if}
	</div>
	{@render children()}
	{#if error}
		<p class="msg error" role="alert">{error}</p>
	{/if}
</div>

<style>
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
	}
	.head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.lbl {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		min-width: 0;
	}
	label {
		font-weight: 600;
		font-size: var(--text-sm);
		color: var(--text);
	}
	.req {
		color: var(--danger);
		margin-left: 2px;
	}
	.aside {
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.msg {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.msg.error {
		color: var(--danger);
	}
</style>
