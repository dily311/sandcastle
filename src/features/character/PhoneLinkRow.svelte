<script lang="ts">
	// 대화 옵션 "폰과 연결" (5-H-1·6, ADR-034 ⓐ): 일반 대화 ↔ 폰 대화를 사용자가 직접 잇는다.
	// 옵션이 꺼져 있으면 후보 목록을 읽지 않는다.
	// - 연결된 대화로 이동, 지금 프리셋에 {{phone_link}} 자리가 없으면 안내
	// - 폰 방에서: 이야기 시각(짝 일반 대화의 datetime 변수)을 보이고 고치면 그 변수에 씀 (ⓑ)
	import { _ } from "svelte-i18n";
	import { ExternalLink, Trash2 } from "@lucide/svelte";
	import { IconButton, Input, Select, Switch, Textarea } from "$shared/ui";
	import { handoffOf } from "$features/phone/switch.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { nav } from "$app/nav.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { pluginSetting } from "$shared/stores/aiTools.svelte";
	import { library, type Conversation } from "./library.svelte";
	import { presetOf } from "./presetMacros.svelte";
	import UtilMacroNote from "./UtilMacroNote.svelte";
	import { lookup, phoneMeta } from "$features/phone/phone.svelte";

	let { conv }: { conv: Conversation } = $props();

	type Link = { on?: boolean; id?: string | null };
	const linkOf = (c: Conversation | undefined) => ((c?.meta as { phoneLink?: Link } | null)?.phoneLink ?? {}) as Link;
	const link = $derived(linkOf(conv));
	const on = $derived(!!link.on);
	let candidates = $state<Conversation[]>([]);

	$effect(() => {
		if (!on) return;
		const id = conv.id;
		void call(commands.listPhoneLinkCandidates(id)).then((list) => {
			if (conv.id === id) candidates = list;
		});
	});

	function labelOf(c: Conversation) {
		if (c.mode !== "phone") return c.title;
		const m = phoneMeta(c);
		const owner = m ? lookup(m.owner)?.name : library.persona(library.convPersonaId(c))?.name;
		const contact = lookup(m ? m.contact : { kind: "character", id: c.characterId })?.name;
		return `${owner ?? "?"} → ${contact ?? "?"} · ${c.title}`;
	}
	// 고른 상대가 지워졌거나 나를 가리키지 않으면 "연결된 대화 없음"으로 보임
	const partner = $derived.by(() => {
		const p = link.id ? (library.conversation(link.id) ?? candidates.find((c) => c.id === link.id)) : undefined;
		return p && linkOf(p).id === conv.id && candidates.some((c) => c.id === p.id) ? p : undefined;
	});
	const options = $derived([{ value: "", label: $_("chatPanel.phoneLinkNone") }, ...candidates.map((c) => ({ value: c.id, label: labelOf(c) }))]);

	// 폰 대화는 백엔드처럼 대화 → 캐릭터 기본 → 폰 기본 → 앱 기본 프리셋
	const preset = $derived(conv.mode === "phone" ? conv.promptPresetId || library.character(conv.characterId)?.defaultPromptPresetId || pluginSetting.value?.phone?.presetId || presetOf(conv) : presetOf(conv));

	async function apply(p: Promise<unknown>, touched: (string | null | undefined)[]) {
		await call(p);
		for (const id of new Set([conv.id, ...touched])) if (id) await library.refresh(id);
	}
	const toggle = (v: boolean) => apply(commands.setPhoneLinkOn(conv.id, v), [link.id]);
	function pick(id: string) {
		if (id === (link.id ?? "")) return;
		const before = link.id;
		if (!id) return apply(commands.unlinkPhoneConversation(conv.id), [before]);
		// 고른 상대가 전에 이어 둔 대화도 풀리므로 함께 다시 읽음
		return apply(commands.linkPhoneConversation(conv.id, id), [before, id, linkOf(library.conversation(id)).id]);
	}
	function open(p: Conversation) {
		void nav.go(p.mode === "phone" ? { page: "phone", app: "messages", convId: p.id } : { page: "character", charId: p.characterId, convId: p.id });
	}

	// ---- 이어 온 장면 (5-M-6-2): 짝에서 넘어올 때 받은 요약. 연결 글 맨 앞에 들어감 ----
	const handoff = $derived.by(() => {
		const h = handoffOf(conv);
		return h && partner && h.from === (partner.mode === "phone" ? "phone" : "chat") ? h : null;
	});
	const editHandoff = (text: string) => apply(commands.setPhoneHandoff(conv.id, text), []);

	// ---- 이야기 시각 (폰 방에서만, AI 변수가 켜졌고 짝 일반 대화 캐릭터에 datetime이 있을 때) ----
	const aiVars = $derived(plugins.on("status") && !!pluginSetting.value?.status?.aiVars);
	const chatSide = $derived(conv.mode === "phone" && aiVars ? partner : undefined);
	$effect(() => {
		const cid = chatSide?.characterId;
		if (cid && !library.varDefs[cid]) void library.loadVarDefs(cid);
	});
	const clockDef = $derived.by(() => {
		const defs = chatSide ? library.varDefs[chatSide.characterId] : undefined;
		return defs?.some((d) => d.aiRead || d.aiWrite) ? defs.find((d) => d.key === "datetime") : undefined;
	});
	const chatVars = $derived(((chatSide?.meta as { variables?: Record<string, unknown> } | null)?.variables ?? {}) as Record<string, unknown>);
	const clock = $derived.by(() => {
		const v = String(chatVars.datetime ?? clockDef?.defaultValue ?? "").trim();
		return /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/.test(v) ? v.replace(" ", "T") : "";
	});
	async function setClock(local: string) {
		if (!chatSide || !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(local)) return;
		await library.patchMeta(chatSide.id, { variables: { ...chatVars, datetime: local.replace("T", " ") } });
	}
</script>

<div class="phone-link">
	<Switch checked={on} label={$_("chatPanel.phoneLinkLabel")} onchange={(v) => void toggle(v)} />
	{#if on}
		{#if candidates.length}
			<div class="pick">
				<Select value={partner?.id ?? ""} {options} aria-label={$_("chatPanel.phoneLinkPickAria")} onchange={(e) => void pick(e.currentTarget.value)} />
				{#if partner}<IconButton label={$_("chatPanel.phoneLinkOpenAria")} size="sm" onclick={() => open(partner)}><ExternalLink /></IconButton>{/if}
			</div>
		{:else}
			<p class="faint">{$_("chatPanel.phoneLinkNoCandidates")}</p>
		{/if}
		{#if partner}
			<UtilMacroNote presetId={preset} macro="phone_link" />
			{#if handoff}
				<div class="handoff">
					<div class="h-head">
						<span>{$_(handoff.from === "phone" ? "phoneSwitch.handoffFromPhone" : "phoneSwitch.handoffFromChat")}</span>
						<IconButton label={$_("phoneSwitch.clearHandoff")} size="sm" onclick={() => void editHandoff("")}><Trash2 /></IconButton>
					</div>
					<Textarea value={handoff.text} rows={3} aria-label={$_("phoneSwitch.handoffAria")} onchange={(e) => void editHandoff(e.currentTarget.value)} />
				</div>
			{/if}
			{#if clockDef}
				<label class="clock">
					<span>{$_("chatPanel.phoneLinkClockLabel")}</span>
					<Input type="datetime-local" value={clock} aria-label={$_("chatPanel.phoneLinkClockLabel")} onchange={(e) => void setClock(e.currentTarget.value)} />
				</label>
			{/if}
		{/if}
	{/if}
</div>

<style>
	.phone-link {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.pick {
		display: flex;
		align-items: center;
		gap: 2px;
		min-width: 0;
	}
	.pick > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
	.clock {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.faint {
		margin: 0;
	}
	.handoff {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.h-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
</style>
