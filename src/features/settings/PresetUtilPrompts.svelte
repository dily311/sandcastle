<script lang="ts">
	// 프리셋의 유틸 프롬프트 (5-F-7-3, ADR-030): 프리셋 > 전역(설정 > 앱 프롬프트) > 기본값.
	// 슬롯마다 접힌 칸. 비워 두면 전역을 따르고, 지금 쓰이는 글은 자리표시로 보인다
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Copy, X } from "@lucide/svelte";
	import type { AppPrompts_Serialize as AppPrompts, PromptSlot } from "$ipc/bindings";
	import { Badge, IconButton, Select, Textarea } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { current, ensureLoaded } from "./pluginSettingForm.svelte";

	/** 프리셋이 고친 글 (슬롯 이름 → 글). 빈 글은 저장하지 않음 */
	let { value = $bindable() }: { value: Record<string, string> } = $props();

	// 백엔드 PresetPrompts::SLOTS와 같은 것만 (번역·그림 프롬프트 쓰기는 프리셋 없이 돌아 전역만)
	const SLOTS = $derived<{ key: keyof AppPrompts; label: string; vars: string }[]>([
		{ key: "chatImages", label: $_("settings.more3.utilSlotChatImages"), vars: "{{img_keys}} · {{img_inprompt}}" },
		{ key: "autoImage", label: $_("settings.more3.utilSlotAutoImage"), vars: "{{auto_image}}" },
		{ key: "multiChar", label: $_("settings.more3.utilSlotMultiChar"), vars: "{{names}} · {{char_emotions}} · {{multi_char}}" },
		{ key: "vars", label: $_("settings.more3.utilSlotVars"), vars: "{{var_list}} · {{vars}}" },
		{ key: "summary", label: $_("settings.more3.utilSlotSummary"), vars: "{max} · {{summary_lang}}" },
		{ key: "ghost", label: $_("settings.more3.utilSlotGhost"), vars: "{{user}} · {{char}} · {{length}}" },
		{ key: "phoneProfile", label: $_("settings.more3.utilSlotPhoneProfile"), vars: "{{char}}" },
		{ key: "snsLinkMessenger", label: $_("settings.more3.utilSlotSnsLinkMessenger"), vars: "{{link_me}} · {{link_them}}" },
		{ key: "phoneMessageTimes", label: $_("settings.more3.utilSlotPhoneMessageTimes"), vars: "" },
		{ key: "phoneGroupChat", label: $_("settings.more3.utilSlotPhoneGroupChat"), vars: "{{names}} · {{user}}" },
		{ key: "phoneGroupWatch", label: $_("settings.more3.utilSlotPhoneGroupWatch"), vars: "{{names}} · {{user}}" },
		{ key: "phoneInvite", label: $_("settings.more3.utilSlotPhoneInvite"), vars: "{{char}} · {{names}} · <invite>" },
		{ key: "phoneSceneMeet", label: $_("settings.more3.utilSlotPhoneSceneMeet"), vars: "[[scene:meet]]" },
		{ key: "phoneStoryTexts", label: $_("settings.more3.utilSlotPhoneStoryTexts"), vars: "<sms from> · [[scene:text]]" },
		{ key: "phoneMeeting", label: $_("settings.more3.utilSlotPhoneMeeting"), vars: "" },
		{ key: "phoneLinkPhone", label: $_("settings.more3.utilSlotPhoneLinkPhone"), vars: "{{link_me}} · {{link_them}} · {{link_summary}} · {{link_messages}} · {{link_last}} · {{link_clock}} · {{phone_link}}" },
		{ key: "phoneLinkChat", label: $_("settings.more3.utilSlotPhoneLinkChat"), vars: "{{link_me}} · {{link_them}} · {{link_summary}} · {{link_messages}} · {{link_last}} · {{link_clock}} · {{phone_link}}" },
		{ key: "peekSummary", label: $_("settings.more3.utilSlotPeekSummary"), vars: "<summary>" },
		{ key: "peekSummaryLine", label: $_("settings.more3.utilSlotPeekSummaryLine"), vars: "{{peek_summary}}" },
		{ key: "gameRules", label: $_("settings.more3.utilSlotGameRules"), vars: $_("settings.more3.utilVarsOnePerLine") },
		{ key: "sceneRules", label: $_("settings.more3.utilSlotSceneRules"), vars: $_("settings.more3.utilVarsOnePerLine") },
		{ key: "giveItemRule", label: $_("settings.more3.utilSlotGiveItemRule"), vars: "<giveItem>" },
		{ key: "storyPlanRules", label: $_("settings.more3.utilSlotStoryPlanRules"), vars: $_("settings.more3.utilVarsOnePerLine") },
		{ key: "npcGuideRule", label: $_("settings.more3.utilSlotNpcGuideRule"), vars: "[Story guide]" },
		{ key: "memoryGraphExtract", label: $_("settings.more3.utilSlotMemoryGraphExtract"), vars: "JSON schema" },
		{ key: "memoryGraphStaticHeader", label: $_("settings.more3.utilSlotMemoryGraphStaticHeader"), vars: "" },
		{ key: "memoryGraphRecallHeader", label: $_("settings.more3.utilSlotMemoryGraphRecallHeader"), vars: "" },
		{ key: "memoryGraphSummarize", label: $_("settings.more3.utilSlotMemoryGraphSummarize"), vars: "JSON schema" },
		{ key: "memoryGraphStoryHeader", label: $_("settings.more3.utilSlotMemoryGraphStoryHeader"), vars: "" },
		{ key: "memoryGraphStateHeader", label: $_("settings.more3.utilSlotMemoryGraphStateHeader"), vars: "" },
		{ key: "memoryGraphRollupRewrite", label: $_("settings.more3.utilSlotMemoryGraphRollupRewrite"), vars: "{{summary_lang}}" },
		{ key: "memoryReferenceHeader", label: $_("settings.more3.utilSlotMemoryReferenceHeader"), vars: "" },
		{ key: "memoryProfileCheck", label: $_("settings.more3.utilSlotMemoryProfileCheck"), vars: "{{char}} · {{user}}" },
		{ key: "memoryProfileUpdate", label: $_("settings.more3.utilSlotMemoryProfileUpdate"), vars: "{{char}} · {{user}} · {{profile_output}}" },
		{ key: "memoryProfileHeader", label: $_("settings.more3.utilSlotMemoryProfileHeader"), vars: "" },
		{ key: "memoryChapters", label: $_("settings.more3.utilSlotMemoryChapters"), vars: "{{chapter_output}}" },
		{ key: "memoryRelationsCheck", label: $_("settings.more3.utilSlotMemoryRelationsCheck"), vars: "{{relations_prev}}" },
		{ key: "memoryRelations", label: $_("settings.more3.utilSlotMemoryRelations"), vars: "{{relations_prev}} · {{relations_output}}" },
		{ key: "memoryNotesRule", label: $_("settings.more3.utilSlotMemoryNotesRule"), vars: "{{char}} · {{user}} · <note>" },
		{ key: "memoryNotesBlock", label: $_("settings.more3.utilSlotMemoryNotesBlock"), vars: "{{notes}}" },
		{ key: "memoryNotesLinked", label: $_("settings.more3.utilSlotMemoryNotesLinked"), vars: "{{source}} · {{notes}}" },
	]);

	let defaults = $state<AppPrompts | null>(null);
	onMount(async () => {
		ensureLoaded();
		defaults = (await call(commands.defaultAppPrompts(), { source: "prompts", silent: true }).catch(() => null)) as AppPrompts | null;
	});

	/** 프리셋이 비었을 때 쓰이는 글과 출처 */
	function fallback(key: keyof AppPrompts): { text: string; from: string } {
		const slot = (current()?.prompts as AppPrompts | undefined)?.[key] as PromptSlot | undefined;
		const chosen = slot?.items.find((v) => v.id === slot.selected)?.text.trim();
		if (chosen) return { text: chosen, from: $_("settings.more3.utilFromGlobal") };
		return { text: defaults?.[key]?.items[0]?.text ?? "", from: $_("settings.more3.utilFromDefault") };
	}
	/** 설정 > 앱 프롬프트에서 이 슬롯에 추가해 둔 글들 (기본값 포함). 골라서 바로 이 프리셋 글로 넣음 (M97-14) */
	function variants(key: keyof AppPrompts): { value: string; label: string }[] {
		const slot = (current()?.prompts as AppPrompts | undefined)?.[key] as PromptSlot | undefined;
		return (slot?.items ?? []).filter((v) => v.text.trim()).map((v) => ({ value: v.id, label: v.name || v.id }));
	}
	function pick(key: keyof AppPrompts, id: string) {
		const slot = (current()?.prompts as AppPrompts | undefined)?.[key] as PromptSlot | undefined;
		const text = slot?.items.find((v) => v.id === id)?.text;
		if (text) set(key, text);
	}
	function set(key: string, text: string) {
		const next = { ...value };
		if (text.trim()) next[key] = text;
		else delete next[key];
		value = next;
	}
</script>

<div class="slots">
	{#each SLOTS as s (s.key)}
		{@const own = !!value[s.key]?.trim()}
		{@const fb = fallback(s.key)}
		{@const vs = variants(s.key)}
		<details class="slot sc-preset-util">
			<summary>
				<span class="nm">{s.label}</span>
				<Badge tone={own ? "accent" : "neutral"}>{own ? $_("settings.more3.utilBadgePreset") : fb.from}</Badge>
			</summary>
			<div class="body">
				<Textarea value={value[s.key] ?? ""} placeholder={fb.text} mono rows={4} autosize maxRows={16} aria-label={$_("settings.more3.utilPromptAria", { values: { label: s.label } })} oninput={(e) => set(s.key, e.currentTarget.value)} />
				<div class="tools">
					<code>{s.vars}</code>
					<span class="sp"></span>
					{#if vs.length > 1}
						<Select
							class="pick"
							value=""
							options={vs}
							placeholder={$_("settings.more3.utilPickPlaceholder")}
							aria-label={$_("settings.more3.utilPickAria", { values: { label: s.label } })}
							onchange={(e) => {
								pick(s.key, e.currentTarget.value);
								e.currentTarget.value = "";
							}}
						/>
					{/if}
					{#if own}
						<IconButton label={$_("settings.more3.utilClearAria", { values: { from: fb.from } })} size="sm" onclick={() => set(s.key, "")}><X /></IconButton>
					{:else}
						<IconButton label={$_("settings.more3.utilCopyAria", { values: { from: fb.from } })} size="sm" disabled={!fb.text} onclick={() => set(s.key, fb.text)}><Copy /></IconButton>
					{/if}
				</div>
			</div>
		</details>
	{/each}
</div>

<style>
	.slots {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-3) 0;
	}
	.slot {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		cursor: pointer;
		font-size: var(--text-sm);
	}
	.nm {
		flex: 1;
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: 0 var(--space-3) var(--space-2);
	}
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.tools code {
		font-size: inherit;
	}
	.sp {
		flex: 1;
	}
	.tools :global(.pick) {
		width: auto;
		max-width: 200px;
	}
</style>
