<script lang="ts">
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { moment as when } from "$/ui/time";
	import type { Moment } from "./moments";
	import People from "./People.svelte";

	let { moment, onclick }: { moment: Moment; onclick: () => void } = $props();
	const phone = $derived(moment.channel !== "scene");
</script>

<button type="button" title={t("moment.open")} {onclick}>
	<span class="top"><time datetime={new Date(moment.from).toISOString()}>{when(moment.from, language())}</time><span><Icon name={phone ? "phone" : "stories"} small />{t(phone ? "moment.phone" : "moment.scene")}</span></span>
	<span class="title">{moment.title}</span>
	<span class="who"><People ids={moment.who} /></span>
</button>

<style>
	button {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		width: 100%;
		min-width: 0;
		padding: var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		text-align: left;
	}
	button:hover {
		background: var(--bg-hover);
	}
	.top {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.top > span {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
	}
	.title {
		display: -webkit-box;
		overflow: hidden;
		font-size: var(--fs-secondary);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	.who {
		display: flex;
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
