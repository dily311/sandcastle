<script lang="ts">
	import { _ } from "svelte-i18n";
	// 폰 화면의 오른쪽 패널
	// - 대화방이면 대화 화면과 같은 공통 탭(대화 설정 · 컨텍스트·프리셋 · 분기)을 ChatPanel로 그대로
	// - 대화방 밖(5-M-8): 개요 = 폰 주인·새 채팅방 기본값, 컨텍스트 = 폰 기본 프리셋의 블록 — 폰에 들어오면 늘 보임
	// - '정보' 탭: 상대 카드와 폰 설정
	import { ExternalLink } from "@lucide/svelte";
	import { Avatar, Button, ProfilePicker, type ProfileOption } from "$shared/ui";
	import PresetInline from "$features/settings/PresetInline.svelte";
	import { current } from "$features/settings/pluginSettingForm.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import PhoneDefaults from "./PhoneDefaults.svelte";
	import SnsContextPanel from "./sns/SnsContextPanel.svelte";
	import { panel } from "$app/panel.svelte";
	import ChatPanel from "$features/character/ChatPanel.svelte";
	import type { ChatBookmark } from "$features/character/bookmarks";
	import { metaOf, type ChatSession } from "$features/character/session.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { nav } from "$app/nav.svelte";
	import { library, type Conversation } from "$features/character/library.svelte";
	import { lookup, phone, type Who } from "./phone.svelte";
	import PhoneSettings from "./PhoneSettings.svelte";
	import ScheduleCard from "./ScheduleCard.svelte";

	let {
		room,
		session,
		onopen,
		onjump,
		oncard,
		draft,
		focus = null,
		sns = false,
	}: {
		/** SNS 앱을 보는 중 (5-M-12): 컨텍스트 탭이 SNS 프리셋·보낼 내용 */
		sns?: boolean;
		room: Conversation | null;
		/** 일과 탭의 상대 (5-M-3): 열어 둔 프로필 또는 채팅방 상대 */
		focus?: Who | null;
		session: ChatSession | null;
		onopen: (id: string, messageId?: string) => void;
		onjump?: (messageId: string, mark?: ChatBookmark) => void;
		oncard?: (mark: ChatBookmark) => void;
		draft?: { get: () => string; set: (v: string) => void };
	} = $props();
	const shared = new Set(["settings", "context", "toc", "bookmarks", "memory", "lint", "branches", "assets", "quickreply", "status"]);
	const chapters = $derived.by(() => {
		const out: Record<string, number> = {};
		let n = 0;
		for (const m of session?.messages ?? []) if (metaOf(m).chapter) out[m.id] = ++n;
		return out;
	});

	// 방은 열 때의 사본일 수 있으니 목록의 최신 대화를 씀 (meta 저장이 바로 보이게)
	const conv = $derived(room ? (library.conversation(room.id) ?? room) : null);
	const contact = $derived(conv ? lookup(phone.contactOf(conv)) : null);
	const status = $derived(
		contact ? (phone.contacts.find((c) => c.contactKind === contact.kind && c.contactId === contact.id)?.status ?? "") : "",
	);

	function openPage(w: Who) {
		void nav.go(w.kind === "persona" ? { page: "persona", personaId: w.id } : { page: "character", charId: w.id });
	}
	const kindLabel = (k: string) => (k === "persona" ? $_("phoneExtra.kindPersona") : $_("phoneExtra.kindChar"));

	// 폰에서의 "나" = 폰 주인. 페르소나(내 폰)와 캐릭터(그 캐릭터의 폰)를 한 목록에서 고른다
	const ownerOptions = $derived<ProfileOption[]>([
		...library.personas.map((p) => ({ id: `persona:${p.id}`, name: p.name, display: p.alias, avatar: p.avatar, avatarFit: p.avatarFit, color: p.color, description: p.description, group: $_("phoneExtra.ownerPersonaGroup") })),
		...library.characters.map((c) => ({ id: `character:${c.id}`, name: c.name, display: null, avatar: c.avatar, avatarFit: c.avatarFit, color: c.color, description: c.description, group: $_("phoneExtra.ownerCharGroup") })),
	]);
	const ownerValue = $derived(phone.prefs.owner ? `${phone.prefs.owner.kind}:${phone.prefs.owner.id}` : null);
	function pickOwner(id: string) {
		const [kind, ...rest] = id.split(":");
		void phone.switchOwner({ kind: kind as Who["kind"], id: rest.join(":") });
	}
	// 대화방 밖 컨텍스트: 새 채팅방이 쓸 프리셋 (폰 기본 → 앱 기본)
	const plug = $derived(current());
	const defaultPreset = $derived(plug?.phone.presetId || appSetting.value?.selectedPreset || null);
	const defaultPresetName = $derived(library.presets.find((p) => p.id === defaultPreset)?.name ?? "");
	$effect(() => {
		if (!appSetting.value) void appSetting.load();
	});

	const me = $derived({
		label: $_("phoneExtra.meOwnerLabel"),
		options: ownerOptions,
		value: ownerValue,
		hint: phone.isCharacterPhone ? $_("phoneExtra.ownerHintChar") : $_("phoneExtra.ownerHintPersona"),
		onchange: pickOwner,
	});
</script>

{#if panel.tab === "schedule"}
	<!-- 일과 (5-M-3): 프로필에서 옮김 — 지금 상태·요일별 일과·고치기·되돌리기·먼저 연락 -->
	{@const who = focus ? lookup(focus) : null}
	<div class="panel-body">
		{#if focus && who}
			<section>
				<h4>{$_("phoneUi.scheduleOf", { values: { name: who.name } })}</h4>
				<ScheduleCard characterId={focus.id} who={focus} proactive={phone.contacts.find((c) => c.contactKind === focus.kind && c.contactId === focus.id)?.proactive ?? false} />
			</section>
		{:else}
			<p class="hint">{$_("phoneUi.scheduleNoFocus")}</p>
		{/if}
	</div>
{:else if sns && panel.tab === "context"}
	<SnsContextPanel />
{:else if conv && session && shared.has(panel.tab)}
	<ChatPanel {conv} {session} {chapters} onjump={onjump ?? (() => {})} {oncard} {onopen} {me} {draft} />
{:else if panel.tab === "context"}
	<!-- 대화방 밖 (5-M-8): 새 채팅방이 쓸 프리셋의 블록 -->
	<div class="panel-body preset-edit">
		<section>
			<h4>{$_("chatPanel.presetHeading")} <span class="hint">{defaultPresetName}</span></h4>
			<PresetInline presetId={defaultPreset} />
		</section>
	</div>
{:else if shared.has(panel.tab)}
	<!-- 대화방 밖 (5-M-8): 폰 개요 — 폰 주인과 새 채팅방 기본값 -->
	<div class="panel-body">
		<section>
			<h4>{$_("phoneUi.panelPhoneHeading")}</h4>
			<ProfilePicker label={me.label} options={me.options} value={me.value} hint={me.hint} onchange={me.onchange} />
		</section>
		<section>
			<h4>{$_("phoneExtra.newRoomDefaultsHeading")}</h4>
			<PhoneDefaults onpreset={() => (panel.tab = "context")} />
		</section>
	</div>
{:else}
<div class="panel-body">
		{#if conv && contact}
			<section>
				<h4>{$_("phoneExtra.partnerHeading")}</h4>
				<div class="card">
					<Avatar name={contact.name} src={fileSrc(contact.avatar)} fit={contact.avatarFit} color={contact.color} size={56} />
					<div class="who">
						<b>{contact.name}</b>
						<small>{kindLabel(contact.kind)}{status ? ` · ${status}` : ""}</small>
					</div>
					<Button size="sm" variant="ghost" onclick={() => openPage(contact)}>{#snippet icon()}<ExternalLink />{/snippet}{$_("phoneExtra.openBtn")}</Button>
				</div>
			</section>

		{/if}

		<!-- 설정 > 폰과 같은 설정 -->
		<PhoneSettings />
</div>
{/if}

<style>
	/* 좁은 패널에서 프리셋 편집기 (ChatPanel과 같음) */
	.preset-edit :global(.sliders) {
		grid-template-columns: minmax(0, 1fr);
	}
	.preset-edit :global(.row:not(.stacked)) {
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.card {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.who {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
		line-height: 1.35;
		font-size: var(--text-sm);
	}
	.who small {
		color: var(--text-muted);
		font-size: var(--text-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
</style>
