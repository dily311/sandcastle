<script lang="ts" generics="T extends string">
	// 제네릭 컴포넌트는 Props 타입을 따로 이름 붙이면 내보내는 타입에서 오류가 나서 바로 적음
	let {
		value = $bindable(),
		options,
		label,
		onchange,
	}: {
		value: T;
		options: { value: T; label: string }[];
		label: string;
		onchange?: (v: T) => void;
	} = $props();

	function select(v: T) {
		value = v;
		onchange?.(v);
	}
	function onkeydown(e: KeyboardEvent) {
		const i = options.findIndex((o) => o.value === value);
		if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
			e.preventDefault();
			const next = options[(i + (e.key === "ArrowRight" ? 1 : options.length - 1)) % options.length];
			select(next.value);
		}
	}
</script>

<div class="segmented" role="radiogroup" aria-label={label} tabindex="-1" {onkeydown}>
	{#each options as o (o.value)}
		<button
			type="button"
			role="radio"
			aria-checked={value === o.value}
			tabindex={value === o.value ? 0 : -1}
			class:selected={value === o.value}
			onclick={() => select(o.value)}
		>
			{o.label}
		</button>
	{/each}
</div>

<style>
	/* 좁은 화면·긴 이름(영어)에서는 줄을 바꾸지 않고 옆으로 밀어 본다 (5-C-2-10) */
	.segmented {
		display: inline-flex;
		max-width: 100%;
		overflow-x: auto;
		scrollbar-width: none;
		padding: 3px;
		gap: 2px;
		background: var(--bg-sunken);
		border-radius: var(--radius-sm);
	}
	button {
		flex: none;
		white-space: nowrap;
		height: calc(var(--control-md) - 6px);
		padding: 0 var(--space-3);
		border: none;
		border-radius: calc(var(--radius-sm) - 2px);
		background: transparent;
		color: var(--text-muted);
		font-weight: 600;
		font-size: var(--text-sm);
		cursor: pointer;
		transition:
			background var(--duration-fast) var(--ease),
			color var(--duration-fast) var(--ease);
	}
	button:hover {
		color: var(--text);
	}
	button:focus-visible {
		outline-offset: -2px;
	}
	.selected {
		background: var(--surface);
		color: var(--text);
		box-shadow: var(--shadow-sm);
	}
</style>
