<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** What the model thought before it answered. `ms` is null while it is still written. Folded until someone opens it. */
	let { text, ms }: { text: string; ms: number | null } = $props();
	const seconds = $derived(ms === null ? 0 : Math.round(ms / 1000));
	const title = $derived(ms === null ? t("thoughts.now") : seconds ? t("thoughts.took", { seconds: String(seconds) }) : t("thoughts.title"));
	/** The newest words stay in sight until someone scrolls away from them. */
	const follow = (element: HTMLElement) => {
		void text;
		if (ms === null && element.scrollHeight - element.scrollTop - element.clientHeight < 80) element.scrollTop = element.scrollHeight;
	};
</script>

<details data-part="thoughts">
	<summary><Icon name="down" small /><span class="title">{title}</span></summary>
	<p {@attach follow}>{text}</p>
</details>

<style>
	details {
		margin-bottom: var(--space-8);
		color: var(--color-text-soft);
	}
	summary {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-pill);
		font: var(--text-body);
		cursor: pointer;
	}
	details:not([open]) > summary :global(.icon) {
		transform: rotate(-90deg);
	}
	p {
		max-height: 16rem;
		padding-left: var(--space-12);
		overflow-y: auto;
		border-left: var(--stroke-thick) solid var(--color-line);
		font: var(--text-body);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		user-select: text;
	}
</style>
