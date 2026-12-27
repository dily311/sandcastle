<script lang="ts">
	let { label, checked, disabled = false, onchange }: { label: string; checked: boolean; disabled?: boolean; onchange: (checked: boolean) => void } = $props();
</script>

<label class="sc-hit" title={label}>
	<span class="sr-only">{label}</span>
	<input class="sr-only" type="checkbox" role="switch" {checked} {disabled} onchange={e => onchange(e.currentTarget.checked)} />
	<span class="track" aria-hidden="true"></span>
</label>

<style>
	label {
		--knob: calc(var(--height-switch) - var(--space-4));
		position: relative;
		display: inline-flex;
		flex: none;
		align-items: center;
		min-height: var(--height-control-small);
		cursor: pointer;
	}
	.track {
		width: var(--width-switch);
		height: var(--height-switch);
		padding: var(--space-2);
		border-radius: var(--radius-round);
		outline: var(--stroke-thin) solid var(--edge-switch, #ffffff00);
		background-color: var(--color-switch-off);
		transition: background-color var(--motion-hover) var(--ease-in-out);
	}
	.track::after {
		display: block;
		width: var(--knob);
		height: var(--knob);
		border-radius: var(--radius-round);
		background-color: var(--color-knob);
		content: "";
		transition: translate var(--motion-hover) var(--ease-in-out);
	}
	label:hover .track {
		background-color: color-mix(in srgb, var(--color-switch-off), var(--color-text) var(--mix-hover));
	}
	input:checked + .track {
		background-color: var(--color-switch-on, var(--color-accent));
	}
	input:checked + .track::after {
		background-color: var(--color-knob-on);
		translate: calc(var(--width-switch) - var(--height-switch)) 0;
	}
	input:disabled + .track {
		opacity: var(--opacity-disabled);
	}
	input:focus-visible + .track {
		outline: var(--stroke-focus) solid var(--color-focus);
		outline-offset: var(--stroke-focus);
	}
</style>
