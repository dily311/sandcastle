<script lang="ts">
	// 대화별 프로필 (5-P-12): 요약할 때 AI가 고쳐 쓴 캐릭터·페르소나의 "지금 상태". 대화 meta.memoryProfile에 있다.
	// 사용자가 고치거나 비워(원본 설명으로) 되돌릴 수 있다. 펼칠 때 다시 읽는다 (자동 요약이 뒤에서 바꿀 수 있음)
	import { untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronRight } from "@lucide/svelte";
	import { Button, HelpTip, Textarea } from "$shared/ui";
	import { toasts } from "$shared/stores/toast.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { library, type Conversation } from "$features/character/library.svelte";

	let { conv, reloadKey = 0 }: { conv: Conversation; reloadKey?: number } = $props();

	type Saved = { character?: string | null; persona?: string | null; cast?: Record<string, string | null> | null; updatedAt?: number | null };
	const saved = $derived(((conv.meta as { memoryProfile?: Saved } | null)?.memoryProfile ?? null) as Saved | null);

	let open = $state(false);
	let character = $state("");
	let persona = $state("");
	// 다인봇 출연진마다 지금 상태 (M48-10): 지금 나오는 출연진 모두 + 요약이 받아 온 사람. 비우면 원본 설명
	let cast = $state<Record<string, string>>({});
	const savedCast = $derived(Object.fromEntries(Object.entries(saved?.cast ?? {}).filter(([, v]) => !!v?.trim())) as Record<string, string>);
	/** 지금 대화방에 나오는 출연진 이름 → 원본 설명 */
	let roomCast = $state<Record<string, string>>({});
	const castNames = $derived([...new Set([...Object.keys(roomCast), ...Object.keys(savedCast)])]);
	async function loadCast() {
		const r = await call(commands.getRoomCast(conv.id), { source: "profile", silent: true }).catch(() => null);
		const next: Record<string, string> = r?.enabled ? Object.fromEntries(r.members.filter((m) => m.enabled && !m.offHere && m.name.trim()).map((m) => [m.name.trim(), m.description])) : {};
		// 입력칸이 그려지기 전에 글을 채워 둔다 (bind:value에 undefined가 가면 안 됨)
		for (const n of Object.keys(next)) cast[n] ??= "";
		roomCast = next;
	}
	let busy = $state(false);

	function fill() {
		character = saved?.character ?? "";
		persona = saved?.persona ?? "";
		cast = { ...Object.fromEntries(Object.keys(untrack(() => roomCast)).map((n) => [n, ""])), ...savedCast };
	}
	$effect(() => {
		void saved;
		fill();
	});
	$effect(() => {
		void reloadKey;
		if (open) void library.refresh(conv.id);
	});
	$effect(() => {
		void conv.id;
		if (open) void loadCast();
	});

	const castDirty = $derived(castNames.some((k) => (cast[k] ?? "").trim() !== (savedCast[k] ?? "").trim()));
	const dirty = $derived(character.trim() !== (saved?.character ?? "").trim() || persona.trim() !== (saved?.persona ?? "").trim() || castDirty);
	const hasAny = $derived(!!saved?.character?.trim() || !!saved?.persona?.trim() || Object.keys(savedCast).length > 0);
	const when = $derived(saved?.updatedAt ? new Date(saved.updatedAt).toLocaleString([], { dateStyle: "short", timeStyle: "short" }) : "");

	async function save() {
		busy = true;
		try {
			const c = character.trim();
			const p = persona.trim();
			// 빈 칸은 지운다 (원본 설명을 씀). meta는 json_patch라 null이 그 이름을 지운다
			const castPatch = Object.fromEntries(castNames.map((k) => [k, (cast[k] ?? "").trim() || null]));
			const anyCast = Object.values(castPatch).some((v) => !!v);
			await library.patchMeta(conv.id, {
				memoryProfile: c || p || anyCast ? { character: c || null, persona: p || null, cast: castPatch, updatedAt: Date.now() } : null,
			});
			toasts.success($_("chatPanel.profileSaved"));
		} finally {
			busy = false;
		}
	}
	async function reset() {
		busy = true;
		try {
			await library.patchMeta(conv.id, { memoryProfile: null });
			toasts.success($_("chatPanel.profileReset"));
		} finally {
			busy = false;
		}
	}
</script>

<!-- 머리는 AI 메모 카드와 같은 모양 (M50-8): 접기 · 제목 · 상태 · 도움말 -->
<section class="profile">
	<div class="head">
		<button
			class="fold"
			aria-expanded={open}
			onclick={() => {
				open = !open;
				if (open) void library.refresh(conv.id);
			}}
		>
			<ChevronRight class="chev" />
			<span class="title">{$_("chatPanel.profileHeading")}</span>
			<span class="count">{hasAny ? $_("chatPanel.profileUpdated", { values: { when } }) : $_("chatPanel.profileOriginal")}</span>
		</button>
		<HelpTip text={$_("chatPanel.profileHint")} />
	</div>
	{#if open}
	<label class="field">
		<span>{$_("chatPanel.profileCharacter")}</span>
		<Textarea bind:value={character} rows={5} placeholder={$_("chatPanel.profileEmpty")} />
	</label>
	<label class="field">
		<span>{$_("chatPanel.profilePersona")}</span>
		<Textarea bind:value={persona} rows={4} placeholder={$_("chatPanel.profileEmpty")} />
	</label>
	{#each castNames as name (name)}
		<label class="field">
			<span>{$_("chatPanel.profileCast", { values: { name } })}</span>
			<Textarea bind:value={cast[name]} rows={4} placeholder={roomCast[name]?.trim() || $_("chatPanel.profileEmpty")} />
		</label>
	{/each}
	<div class="bar">
		<Button size="sm" variant="primary" disabled={!dirty || busy} onclick={() => void save()}>{$_("chatPanel.profileSave")}</Button>
		<Button size="sm" disabled={!hasAny || busy} onclick={() => void reset()}>{$_("chatPanel.profileResetBtn")}</Button>
	</div>
	{/if}
</section>

<style>
	.profile {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 32px;
	}
	.fold {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		padding: 0;
		border: none;
		background: none;
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		font-weight: 600;
		cursor: pointer;
	}
	.fold :global(.chev) {
		flex: none;
		width: 14px;
		height: 14px;
		color: var(--text-faint);
		transition: transform var(--duration-fast) var(--ease);
	}
	.fold[aria-expanded="true"] :global(.chev) {
		transform: rotate(90deg);
	}
	.count {
		overflow: hidden;
		font-size: var(--text-xs);
		font-weight: 400;
		color: var(--text-muted);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.bar {
		display: flex;
		gap: var(--space-2);
	}
</style>
