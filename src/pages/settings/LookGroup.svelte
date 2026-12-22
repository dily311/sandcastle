<script lang="ts">
	import { untrack } from "svelte";
	import type { AppSettingsV1_Serialize as Settings } from "$/lib/bindings";
	import { isPlain, PLAIN } from "$/app/people";
	import { lookFrom, lookTo } from "$/app/side/look";
	import LookFields from "$/app/side/LookFields.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Group from "./Group.svelte";

	/** How every story looks that has no look of its own. */
	let { settings }: { settings: Settings } = $props();
	const app = useApp();
	const saved = $derived(lookFrom(settings.textLook));
	const font = $derived(saved.font);
	let look = $state(untrack(() => lookFrom(settings.textLook)));
	// Picking a font of one's own below takes the serif back.
	$effect(() => void (look.font = font));

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.change({ textLook: lookTo(look), ...(look.font === "serif" && settings.textFontId ? { textFontId: "" } : {}) });
	}
	autosave(() => JSON.stringify(look), save);
</script>

<Group title={t("look.app")}>
	<div class="look">
		<LookFields bind:look />
		<div class="foot"><p>{t("look.appHelp")}</p><Button disabled={isPlain(look)} onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button></div>
	</div>
</Group>

<style>
	.look {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-3) 0;
	}
	.foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
