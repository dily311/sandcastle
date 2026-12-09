<script lang="ts">
	// 대화별 프로필 (5-P-12): 요약할 때 AI가 고쳐 쓴 캐릭터·페르소나의 "지금 상태". 대화 meta.memoryProfile에 있다.
	// 사용자가 고치거나 비워(원본 설명으로) 되돌릴 수 있다. 펼칠 때 다시 읽는다 (자동 요약이 뒤에서 바꿀 수 있음)
	import { _ } from "svelte-i18n";
	import { ChevronRight } from "@lucide/svelte";
	import { Button, HelpTip, Textarea } from "$shared/ui";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library, type Conversation } from "$features/character/library.svelte";

	let { conv, reloadKey = 0 }: { conv: Conversation; reloadKey?: number } = $props();

	type Saved = { character?: string | null; persona?: string | null; cast?: Record<string, string | null> | null; updatedAt?: number | null };
	const saved = $derived(((conv.meta as { memoryProfile?: Saved } | null)?.memoryProfile ?? null) as Saved | null);

	let open = $state(false);
	let character = $state("");
	let persona = $state("");
	// 다인봇 출연진마다 지금 상태 (M48-10): 요약이 받아 온 사람만 보인다
	let cast = $state<Record<string, string>>({});
	const savedCast = $derived(Object.fromEntries(Object.entries(saved?.cast ?? {}).filter(([, v]) => !!v?.trim())) as Record<string, string>);
	let busy = $state(false);

	function fill() {
		character = saved?.character ?? "";
		persona = saved?.persona ?? "";
		cast = { ...savedCast };
	}
	$effect(() => {
		void saved;
		fill();
	});
	$effect(() => {
		void reloadKey;
		if (open) void library.refresh(conv.id);
	});

	const castDirty = $derived(Object.keys(savedCast).some((k) => (cast[k] ?? "").trim() !== savedCast[k].trim()));
	const dirty = $derived(character.trim() !== (saved?.character ?? "").trim() || persona.trim() !== (saved?.persona ?? "").trim() || castDirty);
	const hasAny = $derived(!!saved?.character?.trim() || !!saved?.persona?.trim() || Object.keys(savedCast).length > 0);
	const when = $derived(saved?.updatedAt ? new Date(saved.updatedAt).toLocaleString([], { dateStyle: "short", timeStyle: "short" }) : "");

	async function save() {
		busy = true;
		try {
			const c = character.trim();
			const p = persona.trim();
			// 빈 칸은 지운다 (원본 설명을 씀). meta는 json_patch라 null이 그 이름을 지운다
			const castPatch = Object.fromEntries(Object.keys(savedCast).map((k) => [k, (cast[k] ?? "").trim() || null]));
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
	{#each Object.keys(savedCast) as name (name)}
		<label class="field">
			<span>{$_("chatPanel.profileCast", { values: { name } })}</span>
			<Textarea bind:value={cast[name]} rows={4} placeholder={$_("chatPanel.profileEmpty")} />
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
