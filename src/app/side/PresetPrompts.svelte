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
	<h2>{t("preset.prompts")}</h2>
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
</section>

<style>
	h3 {
		margin-top: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.prompt {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		padding: 0.125rem 0.375rem 0.125rem var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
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
		gap: 0.25rem;
		min-height: var(--control-height);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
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
	details[open] > summary > :global(svg) {
		transform: rotate(90deg);
	}
	small {
		flex-shrink: 0;
		padding: 0.125rem 0.375rem;
		border-radius: 0.25rem;
		background: var(--bg-active);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	textarea {
		display: block;
		width: 100%;
		max-height: 50vh;
		margin: var(--space-1) 0 var(--space-2);
		padding: var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-primary);
		font-size: var(--fs-secondary);
		line-height: 1.6;
		resize: vertical;
	}
</style>
