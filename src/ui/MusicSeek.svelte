<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import { formatDuration } from "$/app/music";
	import Range from "./Range.svelte";
	let { time, duration, disabled = false, onseek }: { time: number; duration: number; disabled?: boolean; onseek: (at: number) => unknown } = $props();
	let seeking = $state<number | null>(null);
</script>
<div class="seek">
	<Range label={t("music.seek")} value={time} max={Math.max(1, duration)} {disabled} oninput={at => seeking = at} onchange={at => { onseek(at); seeking = null; }} />
	<div class="times"><span>{formatDuration(seeking ?? time)}</span><span>{formatDuration(duration)}</span></div>
</div>
<style>
	.seek {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8) 0 var(--space-4);
	}
	.times {
		display: flex;
		justify-content: space-between;
		color: var(--color-text-soft);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
</style>
