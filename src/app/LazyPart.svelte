<script lang="ts" generics="P extends Record<string, unknown>">
	import type { Component } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import { showError } from "$/ui/notices.svelte";
	import type { Lazy } from "./lazyLoad.svelte";

	/** Shows `of` once its file is here. Each part has its own `of`, so a slow file of a page already left never shows over the page now open. A dialog that cannot come says so in a notice, and the next time it is opened it is fetched again. */
	let { of, props, dialog = false }: { of: Lazy<Component<P>>; props: P; dialog?: boolean } = $props();
	$effect(() => {
		void of.load().then(() => {
			if (dialog && of.failed) showError(t("lazy.failed"), "LAZY_LOAD_FAILED");
		});
	});
</script>

{#if of.component}
	{@const Shown = of.component}
	<Shown {...props} />
{:else if of.failed && !dialog}
	<EmptyState title={t("lazy.failed")}><Button onclick={() => of.load()}>{t("lazy.retry")}</Button></EmptyState>
{/if}
