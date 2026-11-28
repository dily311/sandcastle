<script lang="ts">
	// 대화 옵션 "폰과 연결" (5-H-1, ADR-034 ⓐ): 일반 대화 ↔ 폰 대화를 사용자가 직접 잇는다.
	// 옵션이 꺼져 있으면 후보 목록을 읽지 않는다.
	import { _ } from "svelte-i18n";
	import { Select, Switch } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { library, type Conversation } from "./library.svelte";
	import { lookup, phoneMeta } from "$features/phone/phone.svelte";

	let { conv }: { conv: Conversation } = $props();

	type Link = { on?: boolean; id?: string | null };
	const link = $derived(((conv.meta as { phoneLink?: Link } | null)?.phoneLink ?? {}) as Link);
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
	// 고른 상대가 지워졌으면(목록에 없음) "연결된 대화 없음"으로 보임
	const linked = $derived(link.id && candidates.some((c) => c.id === link.id) ? link.id : "");
	const options = $derived([{ value: "", label: $_("chatPanel.phoneLinkNone") }, ...candidates.map((c) => ({ value: c.id, label: labelOf(c) }))]);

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
		const theirs = (library.conversation(id)?.meta as { phoneLink?: Link } | null)?.phoneLink?.id;
		return apply(commands.linkPhoneConversation(conv.id, id), [before, id, theirs]);
	}
</script>

<div class="phone-link">
	<Switch checked={on} label={$_("chatPanel.phoneLinkLabel")} onchange={(v) => void toggle(v)} />
	{#if on}
		{#if candidates.length}
			<Select value={linked} {options} aria-label={$_("chatPanel.phoneLinkPickAria")} onchange={(e) => void pick(e.currentTarget.value)} />
		{:else}
			<p class="faint">{$_("chatPanel.phoneLinkNoCandidates")}</p>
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
	.faint {
		margin: 0;
	}
</style>
