<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";
	import Icon from "./Icon.svelte";
	import IconButton from "./IconButton.svelte";
	import Picture from "./Picture.svelte";
	import { held } from "./press";
	import SearchField from "./SearchField.svelte";
	import Tabs from "./Tabs.svelte";
	import { viewer, type Shown } from "./viewing.svelte";

	interface Props {
		/** Null while it is still read. */
		saved: Shown[] | null;
		assets: Shown[];
		/** Left out where there is no conversation. */
		here?: Shown[];
		/** The one in use. */
		current?: string | null;
		busy?: boolean;
		onpick: (picture: Shown) => void;
		onupload: () => void;
		onclose: () => void;
	}
	let { saved, assets, here, current = null, busy = false, onpick, onupload, onclose }: Props = $props();
	const id = $props.id();
	const PAGE = 60;
	type Tab = "saved" | "assets" | "here";
	/** Always starts with what the app already has. */
	let tab = $state<Tab>("saved");
	let query = $state("");
	let most = $state(PAGE);
	const words = $derived(query.trim().toLocaleLowerCase());
	const all = $derived({ saved: saved ?? [], assets, here: here ?? [] }[tab]);
	const found = $derived(words ? all.filter(one => one.name.toLocaleLowerCase().includes(words)) : all);
	$effect(() => {
		void words;
		void tab;
		most = PAGE;
	});
	function onscroll(e: Event) {
		const { scrollHeight, scrollTop, clientHeight } = e.currentTarget as HTMLElement;
		if (most < found.length && scrollHeight - scrollTop - clientHeight < clientHeight) most += PAGE;
	}
	const large = (at: number) => viewer.show(found, at, picture => (viewer.close(), onpick(picture)));
</script>

<Dialog title={t("picker.title")} size="lg" tall {onclose}>
	<div class="top">
		<SearchField bind:value={query} />
		<span class="upload"><Button disabled={busy} onclick={onupload} aria-label={t("picker.upload")} title={t("picker.upload")}><Icon name="plus" small /><span>{t("picker.upload")}</span></Button></span>
	</div>
	<Tabs label={t("picker.from")} value={tab} options={(["saved", "assets", ...(here ? ["here" as const] : [])] as Tab[]).map(value => ({ value, label: t(`picker.${value}`) }))} controls="{id}-panel" onchange={next => (tab = next)} />
	<div class="scroll" role="tabpanel" id="{id}-panel" aria-label={t(`picker.${tab}`)} {onscroll}>
		{#if found.length}
			<ul>
				{#each found.slice(0, most) as picture, i (picture.sha256)}
					<li>
						<button type="button" class="tile" aria-label={picture.name} aria-pressed={picture.sha256 === current} title={picture.name} {@attach held(() => large(i))} onclick={() => onpick(picture)}><Picture sha256={picture.sha256} small /></button>
						<span class="large"><IconButton icon="expand" look="small" label={t("pictures.open", { name: picture.name })} onclick={() => large(i)} /></span>
						<span class="name">{picture.name}</span>
					</li>
				{/each}
			</ul>
		{:else if saved || tab !== "saved"}
			<p>{t(words ? "common.noMatch" : "library.noImages")}</p>
		{/if}
	</div>
</Dialog>

<style>
	.top {
		display: flex;
		gap: var(--space-2);
	}
	.scroll {
		flex: 1;
		min-height: 0;
		margin: 0 calc(-1 * var(--space-1));
		padding: 0 var(--space-1);
		overflow-y: auto;
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(7rem, 1fr));
		gap: var(--space-3) var(--space-2);
		margin: 0;
		padding: var(--space-1) 0;
		list-style: none;
	}
	li {
		position: relative;
		min-width: 0;
		content-visibility: auto;
		contain-intrinsic-size: auto 8.5rem;
	}
	.tile {
		display: block;
		width: 100%;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-item);
		background: var(--bg-sunken);
		aspect-ratio: 1;
		-webkit-touch-callout: none;
	}
	.tile :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.tile[aria-pressed="true"] {
		box-shadow: inset 0 0 0 2px var(--text-secondary);
	}
	.tile[aria-pressed="true"] :global(img) {
		padding: 0.25rem;
		border-radius: var(--radius-item);
	}
	.large {
		position: absolute;
		top: var(--space-1);
		right: var(--space-1);
		border-radius: 0.5625rem;
		background: var(--bg-raised);
		opacity: 0;
		transition: opacity var(--motion-fast);
	}
	li:hover .large,
	.large:focus-within {
		opacity: 1;
	}
	.name {
		display: block;
		margin-top: var(--space-1);
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	p {
		padding: var(--space-8) 0;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: center;
	}
	@media (max-width: 900px) {
		ul {
			grid-template-columns: repeat(3, 1fr);
		}
		.large,
		.upload span {
			display: none;
		}
	}
</style>
