<script lang="ts">
	import { href, type SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** A line of a card that opens a list of its own. */
	let { tab, count }: { tab: SettingsTab; count: number } = $props();
	const { router } = useApp();
</script>

<a
	class="row"
	href={href({ page: "settings", tab })}
	onclick={e => {
		e.preventDefault();
		router.go({ page: "settings", tab });
	}}><span>{t(`settings.${tab}`)}</span><small>{count}</small><Icon name="forward" small /></a
>

<style>
	a {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-setting);
	}
	a:not(:first-child),
	a + :global(.row) {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	span {
		flex: 1;
	}
	small,
	a > :global(.icon) {
		color: var(--color-text-faint);
	}
</style>
