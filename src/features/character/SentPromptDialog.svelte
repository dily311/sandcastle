<script lang="ts">
	// 보낸 메시지 컨텍스트 확인 창 (ChatView와 PhoneRoom이 동일하게 사용).
	// `preview`면 아직 보내지 않은 다음 응답의 프롬프트 (5-O-1, 컨텍스트 탭) — 메시지 없음
	import { _ } from "svelte-i18n";
	import { Dialog } from "$shared/ui";
	import WorldInfoHits from "./WorldInfoHits.svelte";
	import type { ChatSession, Message } from "./session.svelte";

	interface Props {
		prompt: { msg: Message | null; data: Awaited<ReturnType<ChatSession["sentPrompt"]>> | null } | null;
		messageIndex?: number;
		preview?: boolean;
		onclose: () => void;
	}
	let { prompt, messageIndex = 0, preview = false, onclose }: Props = $props();

	// details가 닫혀 있을 때 Chromium(WebView2)의 ::details-content(content-visibility: hidden) 안에
	// 스크롤 가능한 <pre>가 미리 있으면, 열었을 때 합성 레이어가 .body 스크롤을 따라가지 않고 고정되는 버그가 있다.
	// 열린 항목만 본문을 마운트해 content-visibility 전환 경로를 피한다.
	let openMap = $state<Record<number, boolean>>({});
	$effect(() => {
		prompt;
		openMap = {};
	});

	const roleName = $derived<Record<string, string>>({ system: $_("chatExtra.roles.system"), user: $_("chatExtra.roles.user"), assistant: $_("chatExtra.roles.assistant") });
	const sourceName = $derived<Record<string, string>>({
		preset: $_("chatExtra.sources.preset"),
		world_info: $_("chatExtra.sources.world_info"),
		system_rules: $_("chatExtra.sources.system_rules"),
		chat_images: $_("chatExtra.sources.chat_images"),
		dynamic_rules: $_("chatExtra.sources.dynamic_rules"),
		character: $_("chatExtra.sources.character"),
		persona: $_("chatExtra.sources.persona"),
		examples: $_("chatExtra.sources.examples"),
		chat: $_("chatExtra.sources.chat"),
		user_input: $_("chatExtra.sources.user_input"),
		qr: $_("chatExtra.sources.qr"),
		author_note: $_("chatExtra.sources.author_note"),
		memory: $_("chatExtra.sources.memory"),
		summary: $_("chatExtra.sources.summary"),
		memory_graph: $_("chatExtra.sources.memory_graph"),
		memory_profile: $_("chatExtra.sources.memory_profile"),
		recall: $_("chatExtra.sources.recall"),
		inject: $_("chatExtra.sources.inject"),
		plugin: $_("chatExtra.sources.plugin"),
		regen_extra: $_("chatExtra.sources.regen_extra"),
		var_trigger: $_("chatExtra.sources.var_trigger"),
	});
	// 폰 ↔ 대화 연결 글(5-H-2)은 어느 쪽에서 왔는지가 이름이다 (name = "phone" | "chat")
	const srcLabel = (s: { kind: string; name?: string | null }) =>
		s.kind === "phone_link" ? $_(s.name === "phone" ? "chatExtra.sources.phone_link_phone" : "chatExtra.sources.phone_link_chat") : (sourceName[s.kind] ?? s.kind);
</script>

<Dialog
	open={!!prompt}
	title={preview ? $_("chatExtra.sentPrompt.previewTitle") : $_("chatExtra.sentPrompt.title")}
	description={preview ? $_("chatExtra.sentPrompt.previewDesc") : prompt ? $_("chatExtra.sentPrompt.desc", { values: { index: messageIndex + 1 } }) : ""}
	size="lg"
	{onclose}
>
	{#if prompt?.data}
		{@const total = prompt.data.messages.reduce((s, m) => s + m.token, 0)}
		<p class="ptotal">{$_("chatExtra.sentPrompt.summary", { values: { count: prompt.data.messages.length, tokens: total.toLocaleString() } })}</p>
		<ol class="plist">
			{#each prompt.data.messages as pm, i (i)}
				<li>
					<details
						class="prole"
						open={!!openMap[i]}
						ontoggle={(e) => {
							const isOpen = e.currentTarget.open;
							if (!!openMap[i] !== isOpen) openMap[i] = isOpen;
						}}
					>
						<summary>
							<b>{roleName[pm.role] ?? pm.role}</b>{#if pm.source}<span class="psrc" data-kind={pm.source.kind}>{srcLabel(pm.source)}</span>{#if pm.source.name && pm.source.kind !== "phone_link"}<span class="pname">{pm.source.name}</span>{/if}{/if}<span class="ptok">{$_("chatExtra.sentPrompt.tokens", { values: { count: pm.token } })}</span>
						</summary>
						{#if openMap[i]}
							{#if pm.source?.entries?.length}<div class="phits"><WorldInfoHits entries={pm.source.entries} /></div>{/if}
							<pre>{pm.content}</pre>
						{/if}
					</details>
				</li>
			{/each}
		</ol>
	{:else if prompt}
		<p class="ptotal">{$_("chatExtra.sentPrompt.empty")}</p>
	{/if}
</Dialog>

<style>
	.ptotal {
		font-size: var(--text-sm);
		color: var(--text-muted);
		margin-bottom: var(--space-3);
	}
	.plist {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.plist > li {
		min-width: 0;
	}
	.prole {
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.prole summary {
		cursor: pointer;
	}
	.phits {
		margin: var(--space-2) 0;
	}
	.prole summary > b {
		margin-right: var(--space-2);
	}
	.psrc {
		display: inline-block;
		padding: 1px 6px;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		border: 1px solid var(--border);
		color: var(--text-muted);
		font-size: 11px;
		line-height: 1.4;
	}
	.psrc[data-kind="world_info"] {
		background: var(--accent-soft);
		border-color: transparent;
		color: var(--accent);
	}
	.psrc[data-kind="preset"] {
		color: var(--text);
	}
	.pname {
		margin-left: var(--space-1);
		color: var(--text);
		font-weight: 500;
	}
	.ptok {
		margin-left: var(--space-2);
		color: var(--text-faint);
	}
	.plist pre {
		margin: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-family: var(--font-mono);
		font-size: 12px;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 320px;
		overflow: auto;
	}
</style>
