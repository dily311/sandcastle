<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { useApp } from "../state.svelte";
	import { INTO_REPLY, REQUESTS, type Override, type Overrides, type PromptName } from "./presets";

	/** The app's own instructions, said differently while this preset is in use. */
	let { overrides = $bindable() }: { overrides: Overrides } = $props();
	const app = useApp();
	const groups = [
		{ title: "preset.intoReply", names: INTO_REPLY, switched: true },
		{ title: "preset.requests", names: REQUESTS, switched: false },
	] as const;
	const change = (name: PromptName, part: Override) => (overrides = { ...overrides, [name]: { ...overrides[name], ...part } });
</script>

<section>
	<details class="all">
	<summary><Icon name="forward" small /><h2>{t("preset.prompts")}</h2></summary>
	<p class="note">{t("preset.promptsHelp")}</p>
	{#each groups as { title, names, switched } (title)}
		<h3>{t(title)}</h3>
		<div class="list">
			{#each names as name (name)}
				{@const own = overrides[name]}
				<div class="prompt">
					<details>
						<summary>
							<Icon name="forward" small /><span>{t(`prompts.${name}`)}</span>
							{#if own?.on === false}<small>{t("preset.off")}</small>{:else if own?.text?.trim()}<small>{t("preset.own")}</small>{/if}
						</summary>
						<textarea rows="6" aria-label={t(`prompts.${name}`)} placeholder={app.settings?.utilityPrompts[name]} value={own?.text ?? ""} oninput={e => change(name, { text: e.currentTarget.value })}></textarea>
					</details>
					{#if switched}<Switch label={t("side.use", { name: t(`prompts.${name}`) })} checked={own?.on !== false} onchange={on => change(name, { on })} />{/if}
				</div>
			{/each}
		</div>
	{/each}
	</details>
</section>

<style>
	section {
		margin-top: var(--space-16);
		padding-top: var(--space-16);
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.all > summary {
		cursor: pointer;
	}
	.all > summary > h2 {
		display: inline;
		font: var(--text-body-strong);
	}
	h3 {
		margin-top: var(--space-8);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.prompt {
		display: flex;
		align-items: flex-start;
		gap: var(--space-8);
		padding: var(--space-2) var(--space-6) var(--space-2) var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.prompt > :global(:last-child:not(details)) {
		flex-shrink: 0;
		margin-top: 0;
	}
	details {
		flex: 1;
		min-width: 0;
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-control);
		font: var(--text-body-medium);
		cursor: pointer;
		list-style: none;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	summary span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	details[open] > summary > :global(.icon) {
		transform: rotate(90deg);
	}
	small {
		flex-shrink: 0;
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-small);
		background: var(--color-scope-global);
		color: var(--color-on-scope-global);
		font: var(--text-badge);
	}
	textarea {
		display: block;
		width: 100%;
		max-height: 50vh;
		margin: var(--space-4) 0 var(--space-8);
		padding: var(--space-8);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input-card);
		color: var(--color-text);
		font: var(--text-body);
		resize: vertical;
	}
</style>
