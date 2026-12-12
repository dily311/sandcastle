<script lang="ts">
	// 대화별 프로필 (5-P-12): 요약할 때 AI가 고쳐 쓴 캐릭터·페르소나·출연진의 "지금 상태". 대화 meta.memoryProfile에 있다.
	// 출연진 탭처럼 사람마다 한 줄(그림 · 이름 · 지금 상태 미리보기), 누르면 펼쳐 고친다 (M95).
	// 사람마다 저장하거나 비워(원본 설명으로) 되돌릴 수 있다. 펼칠 때 다시 읽는다 (자동 요약이 뒤에서 바꿀 수 있음)
	import { untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronDown, ChevronRight, RotateCcw } from "@lucide/svelte";
	import type { AvatarFit } from "$ipc/bindings";
	import { Avatar, Badge, Button, HelpTip, IconButton, Textarea } from "$shared/ui";
	import { toasts } from "$shared/stores/toast.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { library, type Conversation } from "$features/character/library.svelte";
	import { castFit } from "$features/cast/cast.svelte";

	let { conv, reloadKey = 0 }: { conv: Conversation; reloadKey?: number } = $props();

	type Saved = { character?: string | null; persona?: string | null; cast?: Record<string, string | null> | null; updatedAt?: number | null };
	const saved = $derived(((conv.meta as { memoryProfile?: Saved } | null)?.memoryProfile ?? null) as Saved | null);
	const savedCast = $derived(Object.fromEntries(Object.entries(saved?.cast ?? {}).filter(([, v]) => !!v?.trim())) as Record<string, string>);

	type Kind = "character" | "persona" | "cast";
	interface Person {
		key: string;
		kind: Kind;
		name: string;
		label: string;
		avatar: string | null;
		color: string | null;
		fit: AvatarFit | null;
		/** 원본 설명 (비우면 이것을 씀) */
		original: string;
	}

	let open = $state(false);
	let openKey = $state<string | null>(null);
	let busy = $state(false);

	// 다인봇 출연진마다 지금 상태 (M48-10): 지금 나오는 출연진 모두 + 요약이 받아 온 사람
	type CastInfo = { description: string; avatar: string | null; color: string | null; fit: AvatarFit | null };
	let roomCast = $state<Record<string, CastInfo>>({});
	async function loadCast() {
		const r = await call(commands.getRoomCast(conv.id), { source: "profile", silent: true }).catch(() => null);
		roomCast = r?.enabled
			? Object.fromEntries(
					r.members
						.filter((m) => m.enabled && !m.offHere && m.name.trim())
						.map((m) => [m.name.trim(), { description: m.description, avatar: m.avatar, color: m.color || null, fit: castFit(m.avatarFit) }]),
				)
			: {};
	}

	const people = $derived.by<Person[]>(() => {
		const c = library.character(conv.characterId);
		const p = library.persona(library.convPersonaId(conv));
		const out: Person[] = [
			{
				key: "character",
				kind: "character",
				name: c?.name ?? "",
				label: $_("chatPanel.profileCharacter"),
				avatar: c?.avatar ?? null,
				color: c?.color || null,
				fit: c?.avatarFit ?? null,
				original: c?.description ?? "",
			},
			{
				key: "persona",
				kind: "persona",
				name: p?.name ?? "",
				label: $_("chatPanel.profilePersona"),
				avatar: p?.avatar ?? null,
				color: p?.color || null,
				fit: p?.avatarFit ?? null,
				original: p?.description ?? "",
			},
		];
		for (const name of new Set([...Object.keys(roomCast), ...Object.keys(savedCast)])) {
			const m = roomCast[name];
			out.push({ key: `cast:${name}`, kind: "cast", name, label: $_("chatPanel.profileCastLabel"), avatar: m?.avatar ?? null, color: m?.color ?? null, fit: m?.fit ?? null, original: m?.description ?? "" });
		}
		return out;
	});

	function savedOf(p: Person): string {
		if (p.kind === "character") return saved?.character?.trim() ?? "";
		if (p.kind === "persona") return saved?.persona?.trim() ?? "";
		return savedCast[p.name]?.trim() ?? "";
	}

	// 사람마다 고치는 글 (펼친 사람만 입력칸이 있음). 저장된 글이 바뀌면 고치지 않은 칸은 따라간다
	let drafts = $state<Record<string, string>>({});
	let touched = $state<Record<string, boolean>>({});
	$effect(() => {
		void saved;
		const list = people;
		untrack(() => {
			const next: Record<string, string> = {};
			for (const p of list) next[p.key] = touched[p.key] ? (drafts[p.key] ?? "") : savedOf(p);
			drafts = next;
		});
	});
	const dirtyOf = (p: Person) => (drafts[p.key] ?? "").trim() !== savedOf(p);

	$effect(() => {
		void reloadKey;
		if (open) void library.refresh(conv.id);
	});
	$effect(() => {
		void conv.id;
		if (open) void loadCast();
	});

	const hasAny = $derived(!!saved?.character?.trim() || !!saved?.persona?.trim() || Object.keys(savedCast).length > 0);
	const when = $derived(saved?.updatedAt ? new Date(saved.updatedAt).toLocaleString([], { dateStyle: "short", timeStyle: "short" }) : "");

	/** 한 사람의 지금 상태만 바꾼다 (null = 원본 설명으로). 모두 비면 프로필을 지운다 */
	async function savePerson(p: Person, value: string | null) {
		busy = true;
		try {
			const v = value?.trim() || null;
			const character = p.kind === "character" ? v : saved?.character?.trim() || null;
			const persona = p.kind === "persona" ? v : saved?.persona?.trim() || null;
			const castLeft = Object.keys(savedCast).filter((n) => !(p.kind === "cast" && n === p.name)).length > 0;
			const any = !!character || !!persona || castLeft || (p.kind === "cast" && !!v);
			// meta는 json_patch라 cast의 null이 그 이름을 지운다
			await library.patchMeta(conv.id, {
				memoryProfile: any ? { character, persona, cast: p.kind === "cast" ? { [p.name]: v } : {}, updatedAt: Date.now() } : null,
			});
			touched = { ...touched, [p.key]: false };
			toasts.success(v ? $_("chatPanel.profileSaved") : $_("chatPanel.profileReset"));
		} finally {
			busy = false;
		}
	}
	async function resetAll() {
		busy = true;
		try {
			await library.patchMeta(conv.id, { memoryProfile: null });
			touched = {};
			toasts.success($_("chatPanel.profileReset"));
		} finally {
			busy = false;
		}
	}
	const oneLine = (s: string) => s.replace(/\s+/g, " ").trim();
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
		<ul class="people">
			{#each people as p (p.key)}
				{@const isOpen = openKey === p.key}
				{@const now = savedOf(p)}
				<li class="member" class:open={isOpen}>
					<div class="row-head">
						<button class="toggle" aria-expanded={isOpen} onclick={() => (openKey = isOpen ? null : p.key)}>
							{#if isOpen}<ChevronDown />{:else}<ChevronRight />{/if}
							<Avatar name={p.name || p.label} src={fileSrc(p.avatar)} color={p.color} fit={p.fit} size={28} />
							<span class="t">
								<b>{p.name || p.label}</b>
								{#if !isOpen}<small class:orig={!now}>{now ? oneLine(now) : $_("chatPanel.profileOriginalShort")}</small>{/if}
							</span>
						</button>
						<Badge>{p.label}</Badge>
						{#if now && !isOpen}
							<IconButton size="sm" label={$_("chatPanel.profileResetOne", { values: { name: p.name || p.label } })} disabled={busy} onclick={() => void savePerson(p, null)}><RotateCcw /></IconButton>
						{/if}
					</div>
					{#if isOpen}
						<div class="body">
							<Textarea
								bind:value={() => drafts[p.key] ?? "", (v) => ((drafts = { ...drafts, [p.key]: v }), (touched = { ...touched, [p.key]: true }))}
								rows={4}
								autosize
								maxRows={16}
								placeholder={p.original.trim() || $_("chatPanel.profileEmpty")}
								aria-label={$_("chatPanel.profileFieldAria", { values: { name: p.name || p.label } })}
							/>
							<div class="foot">
								<span class="status">{dirtyOf(p) ? $_("chatPanel.profileEditing") : now ? $_("chatPanel.profileChanged") : $_("chatPanel.profileOriginal")}</span>
								<Button size="sm" disabled={!now || busy} onclick={() => void savePerson(p, null)}>{$_("chatPanel.profileResetBtn")}</Button>
								<Button size="sm" variant="primary" disabled={!dirtyOf(p) || busy} onclick={() => void savePerson(p, drafts[p.key] ?? "")}>{$_("chatPanel.profileSave")}</Button>
							</div>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
		{#if hasAny}
			<div class="bar">
				<Button size="sm" variant="ghost" disabled={busy} onclick={() => void resetAll()}>{$_("chatPanel.profileResetAll")}</Button>
			</div>
		{/if}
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
	/* 출연진 탭의 사람 한 줄과 같은 모양 (CastMemberItem) */
	.people {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
	}
	.member {
		list-style: none;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.member.open {
		border-color: var(--border-strong);
	}
	.row-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
	}
	.toggle {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		padding: 2px 0;
		border: none;
		background: transparent;
		text-align: left;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.toggle > :global(svg) {
		flex: none;
		width: 15px;
		height: 15px;
		color: var(--text-muted);
	}
	.t {
		display: flex;
		flex-direction: column;
		min-width: 0;
		line-height: 1.35;
	}
	.t b {
		font-size: var(--text-sm);
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.t small {
		font-size: var(--text-xs);
		color: var(--text-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.t small.orig {
		color: var(--text-faint);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3) var(--space-3);
		border-top: 1px solid var(--border);
	}
	.foot {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.status {
		margin-right: auto;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.bar {
		display: flex;
		justify-content: flex-end;
	}
</style>
