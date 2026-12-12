<script lang="ts">
	import HelpTip from "./HelpTip.svelte";

	interface Props {
		checked?: boolean;
		label: string;
		/** 설명: 라벨 옆 ? 툴팁 (M48-5) */
		description?: string;
		disabled?: boolean;
		onchange?: (checked: boolean) => void;
		/** 라벨을 화면에 숨기고 낭독기에만 */
		hideLabel?: boolean;
	}
	let { checked = $bindable(false), label, description, disabled = false, onchange, hideLabel = false }: Props =
		$props();
	const id = `sw-${Math.random().toString(36).slice(2, 9)}`;

	function toggle() {
		if (disabled) return;
		checked = !checked;
		onchange?.(checked);
	}
</script>

<div class="switch-row" class:disabled>
	{#if !hideLabel}
		<span class="text">
			<label class="label" for={id}>{label}</label>
			{#if description}<HelpTip text={description} {label} />{/if}
		</span>
	{/if}
	<button
		{id}
		type="button"
		role="switch"
		aria-checked={checked}
		aria-label={hideLabel ? label : undefined}
		class="switch"
		class:on={checked}
		{disabled}
		onclick={toggle}
	>
		<span class="thumb"></span>
	</button>
</div>

<style>
	.switch-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-4);
	}
	.text {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		min-width: 0;
	}
	.label {
		cursor: pointer;
	}
	.label {
		font-weight: 500;
	}
	.switch {
		position: relative;
		flex: none;
		width: 38px;
		height: 22px;
		padding: 0;
		border: none;
		border-radius: var(--radius-full);
		background: var(--border-strong);
		cursor: pointer;
		transition: background var(--duration) var(--ease);
	}
	/* 손가락: 보이는 크기는 그대로, 누르는 범위만 --touch-target까지 (M96-4) */
	@media (pointer: coarse) {
		.switch::after {
			content: "";
			position: absolute;
			left: 50%;
			top: 50%;
			width: max(100%, var(--touch-target));
			height: max(100%, var(--touch-target));
			transform: translate(-50%, -50%);
		}
	}
	.switch.on {
		background: var(--accent);
	}
	.thumb {
		position: absolute;
		top: 3px;
		left: 3px;
		width: 16px;
		height: 16px;
		border-radius: 50%;
		background: white;
		box-shadow: var(--shadow-sm);
		transition: transform var(--duration) var(--ease);
	}
	.on .thumb {
		transform: translateX(16px);
	}
	.disabled {
		opacity: 0.5;
	}
	.disabled .switch,
	.disabled .text {
		cursor: not-allowed;
	}
</style>
