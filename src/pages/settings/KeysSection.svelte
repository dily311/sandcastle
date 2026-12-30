<script lang="ts">
	import { type Action, named, pressed, usable } from "$/app/keys.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const { keys } = useApp();
	/** The one that waits for its new keys. */
	let waiting = $state<Action | null>(null);
	let said = $state("");
	const groups: { title: "keys.app" | "keys.view" | "keys.music"; of: Action[] }[] = [
		{ title: "keys.app", of: ["search", "newStory", "settings"] },
		{ title: "keys.view", of: ["home", "back", "forward", "left", "right"] },
		{ title: "keys.music", of: ["play", "previousTrack", "nextTrack"] },
	];
	const nameOf = (action: Action) => t(`keys.${action}`);

	function listen(e: KeyboardEvent, action: Action) {
		if (waiting !== action || e.key === "Tab") return;
		e.preventDefault();
		e.stopPropagation();
		if (e.key === "Escape") return void (waiting = null);
		const next = pressed(e);
		if (!next) return;
		if (!usable(next)) return void (said = t("keys.needsMore", { keys: named(next).join(" + ") }));
		const before = keys.set(action, next);
		said = before ? t("keys.moved", { name: nameOf(before), keys: named(next).join(" + ") }) : "";
		waiting = null;
	}
	function clear(action: Action) {
		keys.set(action, null);
		[waiting, said] = [null, ""];
	}
</script>

<Section title={t("settings.keys")}>
	{#snippet actions()}<Button disabled={!keys.changed} onclick={() => (keys.reset(), (said = ""))}>{t("keys.reset")}</Button>{/snippet}
	<p role="status">{said || t("keys.help")}</p>
	{#each groups as group (group.title)}
		<Group title={t(group.title)}>
			{#each group.of as action (action)}
				{@const now = keys.of(action)}
				<Row label={nameOf(action)}>
					<div class="keys">
						<button
							type="button"
							class="sc-press sc-edge"
							class:waiting={waiting === action}
							aria-label={t("keys.change", { name: nameOf(action), keys: now ? named(now).join(" + ") : t("keys.none") })}
							onclick={e => (([waiting, said] = [waiting === action ? null : action, ""]), e.currentTarget.focus())}
							onkeydown={e => listen(e, action)}
							onblur={() => waiting === action && (waiting = null)}
						>{#if waiting === action}{t("keys.press")}{:else if now}{#each named(now) as part, i (i)}<kbd>{part}</kbd>{/each}{:else}<span>{t("keys.none")}</span>{/if}</button>
						<IconButton icon="close" label={t("keys.clear", { name: nameOf(action) })} disabled={!now} onclick={() => clear(action)} />
					</div>
				</Row>
			{/each}
		</Group>
	{/each}
</Section>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.keys {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	.keys > button:first-child {
		--press-rest: var(--color-input);
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-4);
		min-width: var(--width-tile);
		min-height: var(--height-control);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	.waiting {
		--edge: var(--color-focus);
		color: var(--color-text-soft);
	}
	kbd {
		min-width: var(--space-20);
		padding: 0 var(--space-6);
		border-radius: var(--radius-small);
		background-color: var(--color-hover);
		font: var(--text-caption-medium);
		line-height: var(--space-20);
		text-align: center;
	}
	span {
		color: var(--color-text-faint);
	}
</style>
