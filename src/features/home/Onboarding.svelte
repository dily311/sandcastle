<script lang="ts">
	// 처음 실행 안내 (5-C-6): API 연결 → 캐릭터 → 첫 대화. 단계마다 끝났는지는 데이터로 판단하고(따로 저장 안 함),
	// 다 끝나거나 사용자가 닫으면 보이지 않는다(닫음만 이 기기에 저장). 홈과 빈 캐릭터 목록이 같이 쓴다.
	import { _ } from "svelte-i18n";
	import { Check, KeyRound, MessageSquare, Users, X } from "@lucide/svelte";
	import { Button, IconButton } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";

	const HIDE_KEY = "sc.onboarding.hidden";
	let hidden = $state(typeof localStorage !== "undefined" && localStorage.getItem(HIDE_KEY) === "1");

	const firstChar = $derived(library.characters[0]);
	const steps = $derived([
		{ id: "api", icon: KeyRound, done: library.apis.length > 0, title: $_("onboarding.apiTitle"), action: $_("onboarding.apiAction"), go: () => nav.go({ page: "settings", tab: "api", edit: "new" }) },
		{ id: "char", icon: Users, done: library.characters.length > 0, title: $_("onboarding.charTitle"), action: $_("onboarding.charAction"), go: () => nav.go({ page: "character" }) },
		{
			id: "chat",
			icon: MessageSquare,
			done: library.conversations.length > 0,
			title: $_("onboarding.chatTitle"),
			action: $_("onboarding.chatAction"),
			go: () => nav.go(firstChar ? { page: "character", charId: firstChar.id } : { page: "character" }),
		},
	]);
	const next = $derived(steps.find((s) => !s.done));
	const show = $derived(library.loaded && !hidden && Boolean(next));

	function hide() {
		hidden = true;
		try {
			localStorage.setItem(HIDE_KEY, "1");
		} catch {
			/* 저장 실패는 무시 */
		}
	}
</script>

{#if show}
	<section class="onboarding sc-onboarding" aria-labelledby="onboarding-title">
		<header>
			<h2 id="onboarding-title">{$_("onboarding.title")}</h2>
			<IconButton size="sm" label={$_("onboarding.hide")} onclick={hide}><X /></IconButton>
		</header>
		<ol>
			{#each steps as s, i (s.id)}
				{@const Icon = s.icon}
				<li class:done={s.done} class:next={next?.id === s.id}>
					<span class="mark" aria-hidden="true">{#if s.done}<Check />{:else}{i + 1}{/if}</span>
					<span class="title"><Icon aria-hidden="true" />{s.title}</span>
					{#if s.done}
						<span class="sr-only">{$_("onboarding.done")}</span>
					{:else}
						<Button size="sm" variant={next?.id === s.id ? "primary" : "ghost"} onclick={s.go}>{s.action}</Button>
					{/if}
				</li>
			{/each}
		</ol>
	</section>
{/if}

<style>
	.onboarding {
		padding: var(--space-4);
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		background: var(--surface);
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-bottom: var(--space-2);
	}
	h2 {
		margin: 0;
		font-size: var(--text-md, 1rem);
	}
	ol {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-2);
		border-radius: var(--radius-md);
	}
	li.next {
		background: var(--accent-soft);
	}
	li.done .title {
		color: var(--text-muted);
		text-decoration: line-through;
	}
	.mark {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		border-radius: 999px;
		border: 1px solid var(--border-strong);
		font-size: var(--text-xs);
		font-weight: 600;
	}
	li.done .mark {
		background: var(--accent);
		border-color: transparent;
		color: var(--text-on-accent);
	}
	.mark :global(svg) {
		width: 14px;
		height: 14px;
	}
	.title {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
	}
	.title :global(svg) {
		width: 16px;
		height: 16px;
		flex: none;
	}
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
	}
</style>
