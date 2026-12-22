<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { themes } from "$/app/appearance";
	import { t } from "$/i18n/index.svelte";
	import type { ColorModeV1 } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";

	const app = useApp();
	const settings = $derived(app.settings);
	const modes: ColorModeV1[] = ["system", "light", "dark"];
</script>

{#if settings}
	<div class="page">
		<section>
			<h2>{t("settings.appearance")}</h2>
			<div class="card">
				<RadioGroup
					label={t("settings.theme")}
					value={settings.theme}
					options={themes.map(x => ({ value: x.id, label: x.name }))}
					onchange={theme => app.change({ theme })}
				/>
				<RadioGroup
					label={t("settings.mode")}
					value={settings.colorMode}
					options={modes.map(value => ({ value, label: t(`settings.mode.${value}`) }))}
					onchange={colorMode => app.change({ colorMode })}
				/>
				<RadioGroup
					label={t("settings.language")}
					value={settings.language}
					options={[
						{ value: "ko", label: "한국어" },
						{ value: "en", label: "English" },
					]}
					onchange={language => app.change({ language })}
				/>
			</div>
		</section>
		<section>
			<h2>{t("settings.about")}</h2>
			<div class="card">
				<div class="row"><span>{t("settings.version")}</span><span>{app.tasks.health?.appVersion}</span></div>
				<Button onclick={() => app.router.go({ page: "diagnostics" })}>{t("settings.diagnostics")}</Button>
			</div>
		</section>
	</div>
{/if}

<style>
	.page {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		width: 100%;
		max-width: var(--narrative-max-width);
		margin: 0 auto;
		padding: var(--space-5);
	}
	h2 {
		margin-bottom: var(--space-3);
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-4);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	.card > :global(button) {
		align-self: flex-start;
		background: var(--bg-main);
	}
	.row {
		display: flex;
		justify-content: space-between;
		font-size: var(--fs-secondary);
	}
</style>
