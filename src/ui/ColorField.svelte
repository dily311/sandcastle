<script lang="ts">
	/** A color to pick, with its code beside it to type or paste. */
	let { label, value, onchange }: { label: string; value: string; onchange: (color: string) => void } = $props();
	function type(field: HTMLInputElement) {
		const typed = field.value.trim().replace(/^#?/, "#").toUpperCase();
		if (/^#[0-9A-F]{6}$/.test(typed)) onchange(typed);
		field.value = value.toUpperCase();
	}
</script>

<div>
	<input class="code" type="text" aria-label={label} value={value.toUpperCase()} spellcheck="false" autocomplete="off" onchange={e => type(e.currentTarget)} />
	<input type="color" aria-label={label} title={label} {value} oninput={e => onchange(e.currentTarget.value)} />
</div>

<style>
	div {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
	}
	.code {
		width: 6rem;
		height: var(--control-height);
		padding: 0 var(--space-2);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-sunken));
		font-size: var(--fs-caption);
		font-variant-numeric: tabular-nums;
	}
	[type="color"] {
		flex-shrink: 0;
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		overflow: hidden;
		border: 1px solid var(--line);
		border-radius: var(--radius-sm);
		background: none;
		cursor: pointer;
	}
	[type="color"]::-webkit-color-swatch-wrapper {
		padding: 0;
	}
	[type="color"]::-webkit-color-swatch {
		border: 0;
	}
</style>
