<script lang="ts">
	let { label, checked, disabled = false, onchange }: { label: string; checked: boolean; disabled?: boolean; onchange: (checked: boolean) => void } = $props();
</script>

<label title={label}>
	<span class="sr-only">{label}</span>
	<input class="sr-only" type="checkbox" role="switch" {checked} {disabled} onchange={e => onchange(e.currentTarget.checked)} />
	<span class="track" aria-hidden="true"></span>
</label>

<style>
	label {
		position: relative;
		display: inline-flex;
		align-items: center;
		min-height: var(--control-height);
		cursor: pointer;
	}
	.track {
		width: var(--switch-width);
		height: var(--switch-height);
		border-radius: var(--radius-pill);
		background: var(--bg-active);
		transition: background var(--motion-fast);
	}
	.track::after {
		display: block;
		width: 0.75rem;
		height: 0.75rem;
		margin: 0.1875rem;
		border-radius: var(--radius-round);
		background: var(--bg-main);
		content: "";
		transition: transform var(--motion-fast);
	}
	input:checked + .track {
		background: var(--text-secondary);
	}
	input:checked + .track::after {
		transform: translateX(0.875rem);
	}
	label:has(:disabled) {
		cursor: default;
	}
	input:focus-visible + .track {
		outline: 2px solid var(--focus-ring);
		outline-offset: var(--space-05);
	}
</style>
