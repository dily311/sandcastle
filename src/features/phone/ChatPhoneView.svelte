<script lang="ts">
	// 대화방 패널의 폰 탭: 이 대화방의 페르소나가 들고 있는 폰 (홈 화면 → 메시지·SNS·X·인터넷·사진첩·카메라).
	// 연락처 = 대화방 캐릭터 + 더한 캐릭터 + 출연진(M46, "출연진" 탭에서 고침). 연락처를 누르면 그 대화방이 패널을 꽉 채워 열린다.
	// SNS는 대화방마다 따로 피드 (계정 = 이 폰의 연락처, 대화 내용은 넣지 않음)
	import { _ } from "svelte-i18n";
	import { untrack } from "svelte";
	import { Aperture, BookOpen, CalendarDays, Camera, ChevronLeft, Contact, EyeOff, Globe, Image as ImageIcon, MessageCircle, Pencil, Plus, Search, Settings, Trash2, UserPlus, Users } from "@lucide/svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import SnsApp from "./sns/SnsApp.svelte";
	import XApp from "./sns/XApp.svelte";
	import ThreadicApp from "./sns/ThreadicApp.svelte";
	import PhoneAlbum from "./PhoneAlbum.svelte";
	import PhoneCamera from "./PhoneCamera.svelte";
	import PhoneCalendar from "./PhoneCalendar.svelte";
	import PhoneDefaults from "./PhoneDefaults.svelte";
	import PhoneDataSection from "./PhoneDataSection.svelte";
	import PhoneApiDialog from "./PhoneApiDialog.svelte";
	import { Avatar, ContextMenu, type MenuItem } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { library, lastAt, type Conversation } from "$features/character/library.svelte";
	import PhoneRoom from "./PhoneRoom.svelte";
	import PhoneCharacterPickDialog from "./PhoneCharacterPickDialog.svelte";
	import CastImportDialog from "$features/cast/CastImportDialog.svelte";
	import { castEditor } from "$features/cast/cast.svelte";
	import { castStore } from "$features/character/castStore.svelte";
	import { panel } from "$app/panel.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { chatPhone, castLook, createGroup, deleteRoom, groupCandidates, groupLook, groupMembers, hostedOwner, memberLook, type CastMember, type GroupMember, type Look } from "./chatPhone.svelte";
	import GroupAvatar from "./GroupAvatar.svelte";
	import PhoneGroupDialog from "./PhoneGroupDialog.svelte";
	import { isMultiBotChar, lookup, phone, wallpaperCss } from "./phone.svelte";
	import { phoneSchedule } from "./schedule.svelte";
	import "./phoneUi.css";
	import BackgroundPicker from "$shared/ui/BackgroundPicker.svelte";
	import { theme } from "$app/theme.svelte";
	import { pickFiles } from "$shared/ipc/dialog";

	let { conv }: { conv: Conversation } = $props();

	const hostId = $derived(conv.id);
	$effect(() => {
		void chatPhone.load(hostId);
	});

	let room = $state<Conversation | null>(null);
	/** 폰 화면: 홈 또는 앱 하나 */
	type Screen = "home" | "messages" | "contacts" | "sns" | "x" | "internet" | "photos" | "camera" | "calendar" | "settings";
	let screen = $state<Screen>("home");
	/** 이 대화방 폰의 사진첩 (전역 폰 사진첩과 섞이지 않게) */
	const album = $derived(`room:${conv.id}`);
	// 대화를 바꿨다 돌아오면 그 대화방 폰에서 열어 둔 화면·폰 대화 그대로 (대화방마다 기억)
	$effect(() => {
		const v = chatPhone.views.get(hostId);
		untrack(() => {
			screen = (v?.screen as Screen | undefined) ?? "home";
			const r = v?.roomId ? library.conversation(v.roomId) : undefined;
			room = r && r.hostConversationId === hostId ? r : null;
		});
	});
	$effect(() => {
		chatPhone.views.set(hostId, { screen, roomId: room?.id ?? null });
	});
	// 전역 폰의 대화방 링크로 왔으면 그 폰 대화를 연다
	$effect(() => {
		const req = chatPhone.openRequest;
		if (!req || req.hostId !== hostId) return;
		const r = library.conversation(req.roomId);
		untrack(() => {
			chatPhone.openRequest = null;
			if (!r) return;
			screen = "messages";
			room = r;
		});
	});
	// 스케줄 상태: 호스트 캐릭터·더한 캐릭터·출연진의 지금 일과를 1분마다 (출연진은 이 대화방 몫이 있으면 그것, M97-12)
	$effect(() => {
		if (plugins.on("schedule")) void phoneSchedule.loadOverrides(conv.id);
	});
	$effect(() => {
		if (!plugins.on("schedule")) return;
		const keys = rows.map((r) => phoneSchedule.keyIn(r.look.kind, r.look.id, conv.id)).filter((k): k is string => !!k);
		if (!keys.length) return;
		return phoneSchedule.track(keys);
	});
	let importing = $state(false);
	/** 메신저 설정 (새 대화방 기본 배경화면·이모티콘, 폰 API) */
	let settingsOpen = $state(false);
	let picking = $state(false);
	/** 단체 채팅방 만들기 (M68): 이 대화방 폰의 캐릭터 연락처·출연진을 초대 */
	let groupNew = $state<Look[] | null>(null);
	async function openGroupNew() {
		groupNew = await groupCandidates(hostId);
	}
	async function saveGroup(title: string, members: GroupMember[], withOwner: boolean) {
		const m = members[0];
		if (withOwner && members.length === 1 && m.kind !== "persona") {
			room = await chatPhone.open(hostId, m.kind, m.id);
			return;
		}
		const c = await createGroup(hostId, title, members, withOwner);
		if (c) room = c;
	}
	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[] } | null>(null);

	const owner = $derived(hostedOwner(conv));
	const ownerWho = $derived(owner ? { kind: "persona" as const, id: owner.id } : null);
	/** `chat`: 연락처에 없는 출연진과의 폰 대화 (같은 이름의 대화방 출연진에 가려졌거나 꺼짐, M48-6) — 열기·지우기만 */
	type Row = { look: Look; removable: "character" | "cast" | "chat" | null; cast?: CastMember; chat?: Conversation };
	const rows = $derived.by(() => {
		const out: Row[] = [];
		const seen = new Set<string>();
		const add = (id: string | null | undefined, removable: Row["removable"]) => {
			const c = lookup(id ? { kind: "character", id } : null);
			if (!c || seen.has(c.id)) return;
			seen.add(c.id);
			out.push({ look: { ...c, kind: "character" }, removable });
		};
		// 다인봇(출연진이 있거나 다인봇 태그가 있는 호스트 봇)은 세계관 설정이므로 연락처에 표시하지 않는다
		const isMultiBot = chatPhone.cast.length > 0 || isMultiBotChar(library.character(conv.characterId));
		if (!isMultiBot) add(conv.characterId, null);
		for (const c of chatPhone.characters) add(c.characterId, "character");
		for (const c of chatPhone.cast) out.push({ look: castLook(c), removable: "cast", cast: c });
		const shown = new Set(chatPhone.cast.map((c) => c.id));
		for (const chat of chatPhone.chats(hostId)) {
			const m = (chat.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			if (m?.kind !== "cast" || !m.id || shown.has(m.id)) continue;
			shown.add(m.id);
			const known = chatPhone.known[m.id];
			const look: Look = known ? castLook(known) : { kind: "cast", id: m.id, name: chat.title, avatar: null, avatarFit: null, color: null, description: "" };
			out.push({ look, removable: "chat", chat });
		}
		return out;
	});

	/** 목록에 보일 상태메시지 (설정한 것만. 캐릭터 설명·일과는 보이지 않음) */
	function statusOf(r: Row): string {
		if (r.cast) return r.cast.status.trim();
		if (r.look.kind === "character") return chatPhone.characters.find((c) => c.characterId === r.look.id)?.status.trim() ?? "";
		return "";
	}

	/** 연락처와의 대화방 (있으면): 미리보기·최근 순 정렬용 */
	function chatOf(l: Look): Conversation | undefined {
		return chatPhone.chats(hostId).find((c) => {
			const m = (c.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			return l.kind === "cast" ? m?.kind === "cast" && m.id === l.id : !m && c.characterId === l.id;
		});
	}

	async function openRow(r: Row) {
		if (r.chat) {
			room = r.chat;
			return;
		}
		if (r.look.kind !== "character" && r.look.kind !== "cast") return;
		room = await chatPhone.open(hostId, r.look.kind, r.look.id);
	}

	function addMenu(e: MouseEvent) {
		const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = {
			at: { x: b.right, y: b.bottom + 4, align: "end" },
			items: [
				{ label: $_("chatPhone.addCharacter"), icon: UserPlus, onselect: () => (picking = true) },
				{ label: $_("chatPhone.editCast"), icon: Users, onselect: () => (panel.tab = "cast") },
				{ label: $_("chatPhone.fromLorebook"), icon: BookOpen, onselect: () => (importing = true) },
			],
		};
	}

	function rowMenu(e: MouseEvent, r: Row) {
		e.preventDefault();
		if (!r.removable) return;
		const items: MenuItem[] = [];
		if (r.chat) {
			items.push({ label: $_("chatPhone.deleteChat"), icon: Trash2, danger: true, onselect: () => void library.remove(r.chat!.id) });
		} else if (r.cast) {
			items.push({ label: $_("chatPhone.editCast"), icon: Pencil, onselect: () => (panel.tab = "cast") });
			// 캐릭터 출연진은 캐릭터에 딸려 있어 여기서는 이 대화방에서만 끈다
			if (r.cast.characterId) items.push({ label: $_("chatPhone.castOffHere"), icon: EyeOff, onselect: () => void offHere(r.look.id) });
			else items.push({ label: $_("chatPhone.removeContact"), icon: Trash2, danger: true, onselect: () => void remove(r) });
		} else {
			items.push({ label: $_("chatPhone.removeContact"), icon: Trash2, danger: true, onselect: () => void remove(r) });
		}
		menu = { at: { x: e.clientX, y: e.clientY }, items };
	}

	/** 채팅 목록 메뉴 (오른쪽 클릭·꾹 누르기): 채팅방 지우기 */
	function chatMenu(e: MouseEvent, c: Conversation) {
		e.preventDefault();
		menu = { at: { x: e.clientX, y: e.clientY }, items: [{ label: $_("phoneUi.deleteRoomMenu"), icon: Trash2, danger: true, onselect: () => void deleteRoom(c) }] };
	}

	async function remove(r: Row) {
		if (r.removable === "cast") {
			const chats = await castEditor.phoneChats(r.look.id);
			const message = chats ? $_("chatPhone.removeCustomChats", { values: { count: chats } }) : $_("chatPhone.removeCustomBody");
			const ok = await confirmAction({ title: $_("chatPhone.removeCustomTitle", { values: { name: r.look.name } }), message, confirmLabel: $_("common.delete"), danger: true });
			if (!ok) return;
			await castEditor.remove(r.look.id);
			chatPhone.forgetCast(r.look.id);
		} else if (r.removable === "character") {
			await chatPhone.removeCharacter(hostId, r.look.id);
		}
	}
	async function offHere(id: string) {
		await call(commands.setRoomCastOff(hostId, id, true), { source: "phone" });
		castStore.forget();
		await chatPhone.load(hostId);
	}
	// ---- 메신저 (M48-7): 친구 탭·채팅 탭, 연락처 앱 ----
	let tab = $state<"friends" | "chats">("friends");
	let search = $state("");
	const shownRows = $derived(search.trim() ? rows.filter((r) => r.look.name.toLowerCase().includes(search.trim().toLowerCase())) : rows);
	const chatRows = $derived(
		chatPhone
			.chats(hostId)
			.map((c) => {
				const g = groupMembers(c);
				return { c, look: g ? groupLook(c, g) : rows.find((r) => r.chat?.id === c.id || chatOf(r.look)?.id === c.id)?.look };
			})
			.sort((a, b) => (phone.previews[b.c.id]?.at ?? lastAt(b.c)) - (phone.previews[a.c.id]?.at ?? lastAt(a.c))),
	);
	const unread = $derived(chatPhone.chats(hostId).reduce((n, c) => n + (phone.previews[c.id]?.unread ?? 0), 0));
	$effect(() => {
		if (screen === "messages" && !room) void phone.loadPreviews(chatPhone.chats(hostId));
	});
	function when(at: number) {
		const d = new Date(at);
		return d.toDateString() === new Date().toDateString() ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : d.toLocaleDateString();
	}
	async function uploadWallpaper() {
		const paths = await pickFiles([{ name: $_("phoneExtra.imageFileLabel"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], true);
		if (!paths.length) return;
		await theme.addBackgrounds(paths, false);
		const last = theme.setting.backgrounds?.at(-1);
		if (last) phone.setRoomWallpaper(hostId, last);
	}
</script>

<div class="chat-phone sc-chat-phone">
	{#if room}
		{#key room.id}
			<PhoneRoom conv={room} embedded onback={() => (room = null)} />
		{/key}
	{:else if screen === "home"}
		<div class="home" style:--wall={wallpaperCss(phone.roomWallpaper(hostId))}>
			<div class="whose">{$_("chatPhone.ownerPhone", { values: { name: owner?.name ?? $_("phoneUi.meFallback") } })}</div>
			<div class="apps">
				<button class="app" onclick={() => (screen = "messages")}><span class="ic msg"><MessageCircle /></span>{$_("phoneUi.appMessages")}</button>
				<button class="app" onclick={() => (screen = "contacts")}><span class="ic contact"><Contact /></span>{$_("phoneUi.appContacts")}</button>
				<button class="app" onclick={() => (screen = "photos")}><span class="ic photos"><ImageIcon /></span>{$_("phoneUi.appPhotos")}</button>
				{#if plugins.on("schedule")}<button class="app" onclick={() => (screen = "calendar")}><span class="ic calendar"><CalendarDays /></span>{$_("phoneUi.appCalendar")}</button>{/if}
				{#if plugins.on("imagegen")}<button class="app" onclick={() => (screen = "camera")}><span class="ic camera"><Camera /></span>{$_("phoneUi.appCamera")}</button>{/if}
				<button class="app" onclick={() => (screen = "sns")}><span class="ic sns"><Aperture /></span>{$_("phoneSns.appName")}</button>
				<button class="app" onclick={() => (screen = "x")}>
					<span class="ic x-ic">
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path fill="currentColor" d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z" />
						</svg>
					</span>{$_("phoneX.appName")}
				</button>
				<button class="app" onclick={() => (screen = "internet")}><span class="ic internet"><Globe /></span>{$_("phoneThreadic.appName")}</button>
				<button class="app" onclick={() => (screen = "settings")}><span class="ic set"><Settings /></span>{$_("phoneUi.appSettings")}</button>
			</div>
		</div>
	{:else if screen === "sns" && ownerWho}
		<div class="app-screen"><SnsApp owner={ownerWho} host={conv.id} onback={() => (screen = "home")} /></div>
	{:else if screen === "x" && ownerWho}
		<div class="app-screen"><XApp owner={ownerWho} host={conv.id} onback={() => (screen = "home")} /></div>
	{:else if screen === "internet" && ownerWho}
		<div class="app-screen"><ThreadicApp owner={ownerWho} host={conv.id} onback={() => (screen = "home")} /></div>
	{:else if screen === "photos"}
		<div class="app-screen"><PhoneAlbum {album} chatIds={chatPhone.chats(hostId).map((c) => c.id)} onback={() => (screen = "home")} oncamera={plugins.on("imagegen") ? () => (screen = "camera") : undefined} /></div>
	{:else if screen === "calendar" && ownerWho}
		<div class="app-screen"><PhoneCalendar owner={ownerWho} onback={() => (screen = "home")} /></div>
	{:else if screen === "camera"}
		<div class="app-screen"><PhoneCamera {album} onback={() => (screen = "home")} onalbum={() => (screen = "photos")} /></div>
	{:else if screen === "settings"}
		<div class="sc-phone-ui">
			<div class="app-bar">
				<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={() => (screen = "home")}><ChevronLeft /></button>
				<h2 class="grow">{$_("phoneUi.appSettings")}</h2>
			</div>
			<div class="settings">
				<div class="wall">
					<span>{$_("phoneExtra.wallLabel")}</span>
					<BackgroundPicker label={$_("phoneExtra.wallAria")} value={phone.roomWallpaper(hostId)} images={theme.setting.backgrounds ?? []} allowNone={false} onpick={(v) => v && phone.setRoomWallpaper(hostId, v)} onupload={uploadWallpaper} />
				</div>
				<PhoneDefaults onpreset={() => (panel.tab = "context")} />
				<PhoneDataSection host={hostId} />
			</div>
		</div>
	{:else}
		<!-- 메신저·연락처: 전역 폰과 같은 모양 (M48-7, phoneUi.css) -->
		<div class="sc-phone-ui">
			{#if screen === "contacts" || tab === "friends"}
				<div class="app-bar">
					<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={() => (screen = "home")}><ChevronLeft /></button>
					<h2 class="title">{screen === "contacts" ? $_("phoneUi.appContacts") : $_("phoneUi.friendsTitle")}</h2>
					<span class="bar-icons"><button class="plain" aria-label={$_("chatPhone.addAria")} onclick={addMenu}><Plus /></button></span>
				</div>
				<!-- 내 프로필 카드는 메신저 친구 탭에만 (연락처 앱엔 페르소나 정보 없음) -->
				{#if screen !== "contacts"}
					<div class="sc-phone-message-me-card">
						<Avatar name={owner?.name ?? "?"} src={fileSrc(owner?.avatar)} fit={owner?.avatarFit} color={owner?.color ?? undefined} size={52} />
						<div><strong>{owner?.name ?? $_("phoneUi.meFallback")}</strong><span>{$_("phoneUi.myProfile")}</span></div>
					</div>
				{/if}
				{#if rows.length > 6}
					<label class="search"><Search /><input bind:value={search} placeholder={$_("phoneUi.searchFriendPlaceholder")} aria-label={$_("phoneUi.searchFriendAria")} /></label>
				{/if}
				<div class="kakao-scroll">
					<p class="section">{$_("phoneUi.friendsCount", { values: { count: shownRows.length } })}</p>
					<ul class="list inline-list">
						{#each shownRows as r (`${r.look.kind}:${r.look.id}`)}
							{@const sub = statusOf(r)}
							<li>
								<button onclick={() => void openRow(r)} oncontextmenu={(e) => rowMenu(e, r)}>
									<Avatar name={r.look.name} src={fileSrc(r.look.avatar)} fit={r.look.avatarFit} color={r.look.color ?? undefined} size={42} />
									<span class="main"><strong>{r.look.name}</strong>{#if sub}<span class="last">{sub}</span>{/if}</span>
								</button>
							</li>
						{:else}
							<li class="none">
								{$_("phoneUi.noFriends")}<br />
								<button class="link" onclick={() => (importing = true)}>{$_("chatPhone.fromLorebook")}</button>
							</li>
						{/each}
					</ul>
				</div>
			{:else}
				<div class="app-bar">
					<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={() => (screen = "home")}><ChevronLeft /></button>
					<h2 class="grow">{$_("phoneUi.chatsTitle")}</h2>
					<button class="plain" aria-label={$_("phoneUi.groupNewTitle")} title={$_("phoneUi.groupNewTitle")} onclick={() => void openGroupNew()}><Plus /></button>
				</div>
				<ul class="list">
					{#each chatRows as { c, look } (c.id)}
						{@const p = phone.previews[c.id]}
						<li>
							<button onclick={() => (room = c)} oncontextmenu={(e) => chatMenu(e, c)}>
								{#if look?.kind === "group"}
									<GroupAvatar members={(groupMembers(c) ?? []).map(memberLook).filter((x) => !!x)} size={46} />
								{:else}
									<Avatar name={look?.name ?? c.title} src={fileSrc(look?.avatar)} fit={look?.avatarFit} color={look?.color ?? undefined} size={46} />
								{/if}
								<span class="main">
									<span class="row"><strong>{look?.name ?? c.title}</strong><span class="time">{when(p?.at ?? lastAt(c))}</span></span>
									<span class="row"><span class="last">{phone.previewText(c.id) || $_("phoneUi.startChatHint")}</span>{#if p?.unread}<span class="badge">{p.unread}</span>{/if}</span>
								</span>
							</button>
						</li>
					{:else}
						<li class="none">{$_("phoneUi.noChats")}</li>
					{/each}
				</ul>
			{/if}
			{#if screen === "messages"}
				<nav class="kakao-tabs" aria-label={$_("phoneUi.messengerTabsAria")}>
					<button type="button" class:on={tab === "friends"} onclick={() => ((tab = "friends"), (search = ""))}><Users /><span>{$_("phoneUi.friendsTitle")}</span></button>
					<button type="button" class:on={tab === "chats"} onclick={() => ((tab = "chats"), (search = ""))}><span class="tab-ic"><MessageCircle />{#if unread}<i>{unread}</i>{/if}</span><span>{$_("phoneUi.chatsTitle")}</span></button>
					<button type="button" aria-label={$_("phoneUi.messengerSettings")} aria-haspopup="dialog" onclick={() => (settingsOpen = true)}><Settings /><span>{$_("phoneUi.appSettings")}</span></button>
				</nav>
			{/if}
		</div>
	{/if}
</div>

{#if menu}
	<ContextMenu at={menu.at} items={menu.items} onclose={() => (menu = null)} />
{/if}
{#if importing}
	<CastImportDialog bind:open={importing} owner={{ conversationId: conv.id }} ondone={() => void chatPhone.load(hostId)} />
{/if}
{#if groupNew}
	<PhoneGroupDialog candidates={groupNew} me={owner} onsave={saveGroup} onclose={() => (groupNew = null)} />
{/if}
{#if settingsOpen}
	<PhoneApiDialog owner={owner ? { key: `persona:${owner.id}`, name: owner.name } : null} onclose={() => (settingsOpen = false)} />
{/if}
{#if picking}
	<PhoneCharacterPickDialog exclude={rows.filter((r) => r.look.kind === "character").map((r) => r.look.id)} onpick={(id) => void chatPhone.addCharacter(hostId, id)} onclose={() => (picking = false)} />
{/if}

<style>
	.home {
		flex: 1;
		display: flex;
		flex-direction: column;
		padding: var(--space-5) var(--space-4);
		background: linear-gradient(180deg, rgb(0 0 0 / 0.36) 0%, rgb(0 0 0 / 0.16) 55%, rgb(0 0 0 / 0.28) 100%), var(--wall);
		color: white;
	}
	.whose {
		align-self: center;
		margin-bottom: var(--space-5);
		padding: 2px 10px;
		border-radius: 999px;
		background: rgb(0 0 0 / 0.25);
		font-size: 12px;
	}
	.apps {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(64px, 1fr));
		gap: 18px 8px;
	}
	.app {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		font-size: 11.5px;
		font-weight: 500;
		text-shadow: 0 1px 4px rgb(0 0 0 / 0.72);
		cursor: pointer;
	}
	.ic {
		display: grid;
		place-items: center;
		width: 52px;
		height: 52px;
		border-radius: 15px;
		color: white;
		box-shadow: 0 4px 10px rgb(0 0 0 / 0.15);
	}
	.ic :global(svg) {
		width: 26px;
		height: 26px;
	}
	.msg {
		background: var(--accent);
	}
	.photos {
		background: linear-gradient(135deg, #ffb35c, #ff6b8b 55%, #8f6fe0);
	}
	.camera {
		background: #2c2c2e;
	}
	.calendar {
		background: linear-gradient(160deg, #ff8a7a, #e5484d 60%, #c22f3a);
	}
	.sns {
		background: linear-gradient(45deg, #f9ce34, #ee2a7b 50%, #6228d7);
	}
	.x-ic {
		background: #0f1419;
	}
	.internet {
		background: linear-gradient(135deg, #38bdf8, #2563eb 65%, #1d4ed8);
	}
	.contact {
		background: #8e8e93;
	}
	.title {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-1);
	}
	.wall {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.set {
		background: linear-gradient(135deg, #8e8e93, #636366);
	}
	.settings {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: 0 var(--space-4) var(--space-4);
		font-size: var(--text-sm);
	}
	.app-screen {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-height: 0;
		overflow: hidden;
	}
	.chat-phone {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-height: 0;
		overflow: hidden;
	}
	/* 패널 폭에 맞춘 제목 크기 (전역 폰 화면의 22px은 패널의 다른 칸보다 너무 큼) */
	.chat-phone :global(.sc-phone-ui .app-bar h2) {
		font-size: var(--text-md);
		font-weight: 700;
	}
	.chat-phone :global(.sc-phone-room-bar strong) {
		font-size: var(--text-md);
	}
</style>
