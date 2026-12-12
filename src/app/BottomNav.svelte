<script lang="ts">
	// 휴대폰 하단 탐색 (5-C-4-2): 한 손으로 닿는 아래에 주요 화면. 목록 화면에서만 보이고, 대화·게임 플레이 안에서는
	// 숨긴다(메신저 앱처럼 — 입력칸 자리). "더 보기"는 서랍(사이드바: 로어북·이미지·설정·대화 목록)을 연다.
	import { _ } from "svelte-i18n";
	import { Gamepad2, House, Menu, Smartphone, Users } from "@lucide/svelte";
	import { nav, type Page } from "./nav.svelte";
	import { layout } from "./layout.svelte";
	import { plugins, type PluginId } from "$shared/stores/plugins.svelte";

	const items = $derived(
		(
			[
				{ page: "home", label: $_("nav.home"), icon: House },
				{ page: "character", label: $_("nav.character"), icon: Users },
				{ page: "phone", label: $_("nav.phone"), icon: Smartphone, plugin: "phone" },
				{ page: "game", label: $_("nav.game"), icon: Gamepad2, plugin: "game" },
			] as { page: Page; label: string; icon: typeof House; plugin?: PluginId }[]
		).filter((i) => !i.plugin || plugins.on(i.plugin)),
	);
	const cur = $derived(nav.current.page);
</script>

<nav class="bottom-nav sc-bottom-nav" aria-label={$_("nav.bottomAria")}>
	{#each items as it (it.page)}
		{@const Icon = it.icon}
		<button class:on={cur === it.page} aria-current={cur === it.page ? "page" : undefined} onclick={() => nav.go({ page: it.page } as never)}>
			<Icon aria-hidden="true" />
			<span>{it.label}</span>
		</button>
	{/each}
	<button aria-expanded={layout.drawer} onclick={() => (layout.drawer = true)}>
		<Menu aria-hidden="true" />
		<span>{$_("nav.more")}</span>
	</button>
</nav>

<style>
	.bottom-nav {
		display: flex;
		border-top: 1px solid var(--border);
		background: var(--surface);
	}
	button {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 2px;
		min-height: 52px;
		padding: var(--space-1) 0;
		border: none;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	button :global(svg) {
		width: 20px;
		height: 20px;
	}
	button.on {
		color: var(--accent-text, var(--accent));
		font-weight: 600;
	}
	button:focus-visible {
		outline-offset: -2px;
	}
</style>
