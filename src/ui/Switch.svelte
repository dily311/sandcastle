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
		width: 2.5rem;
		height: 1.5rem;
		border-radius: var(--radius-sm);
		background: var(--bg-active);
	}
	.track::after {
		display: block;
		width: 1.125rem;
		height: 1.125rem;
		margin: 0.1875rem;
		border-radius: 0.3125rem;
		background: var(--bg-main);
		content: "";
		transition: transform 0.12s;
	}
	input:checked + .track {
		background: var(--accent);
	}
	input:checked + .track::after {
		transform: translateX(1rem);
	}
	input:focus-visible + .track {
		outline: 2px solid var(--focus-ring);
		outline-offset: 2px;
	}
</style>
