<script lang="ts" generics="T extends string">
	let { label, value, options, onchange }: { label: string; value: T; options: { value: T; label: string }[]; onchange: (value: T) => void } = $props();
	const name = $props.id();
</script>

<div class="row" role="radiogroup" aria-label={label}>
	<span class="label" aria-hidden="true">{label}</span>
	<div class="options">
		{#each options as option (option.value)}
			<label class:on={option.value === value}>
				<input class="sr-only" type="radio" {name} checked={option.value === value} onchange={() => onchange(option.value)} />
				{option.label}
			</label>
		{/each}
	</div>
</div>

<style>
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2) var(--space-4);
	}
	.label {
		font-size: var(--fs-secondary);
	}
	.options {
		display: flex;
		padding: 3px;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		min-height: 28px;
		padding: 0 var(--space-3);
		border-radius: 6px;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		cursor: pointer;
	}
	.on {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	label:focus-within:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
	}
	@media (pointer: coarse) {
		label {
			min-height: var(--touch-target);
		}
	}
</style>
