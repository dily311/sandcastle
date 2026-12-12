<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ExternalLink, Upload } from "@lucide/svelte";
	import type { AvatarFrameShape, CssThemeMeta_Serialize as ThemeMeta, MessageStyle } from "$ipc/bindings";
	import { nav } from "$app/nav.svelte";
	import { theme } from "$app/theme.svelte";
	import { library, type Conversation } from "$features/character/library.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { pickFiles } from "$shared/ipc/dialog";
	import { Avatar, Button, Segmented, Select, Slider, Switch } from "$shared/ui";
	import BackgroundPicker from "$shared/ui/BackgroundPicker.svelte";
	import { BUILTIN_THEMES, defaultColors, withLegacy, type ColorMap } from "$shared/ui/themes";
	import ScrimColorPicker from "$features/settings/ScrimColorPicker.svelte";
	import ThemeCard from "$features/settings/ThemeCard.svelte";
	import StickerPackChoice from "$features/phone/StickerPackChoice.svelte";

	let { conv, inDialog = false }: { conv?: Conversation; inDialog?: boolean } = $props();

	const liveConv = $derived(conv ? (library.conversation(conv.id) ?? conv) : null);
	const isPhoneRoom = $derived(liveConv?.mode === "phone");
	const roomMeta = $derived(
		(liveConv?.meta ?? {}) as {
			phoneWallpaper?: string | null;
			phoneWallpaperOpacity?: number | null;
			phoneWallpaperScrimColor?: string | null;
			phoneStickerPacks?: string[] | null;
		},
	);
	const roomWallpaper = $derived(roomMeta.phoneWallpaper ?? null);
	const roomOpacity = $derived(typeof roomMeta.phoneWallpaperOpacity === "number" ? roomMeta.phoneWallpaperOpacity : 0.25);
	const roomScrimColor = $derived(roomMeta.phoneWallpaperScrimColor ?? null);

	let customThemes = $state<ThemeMeta[]>([]);
	onMount(async () => {
		const list = await call(commands.getThemeList(), { source: "theme", silent: true }).catch(() => []);
		for (const t of list) {
			const empty = !Object.keys(t.colors?.light ?? {}).length && !Object.keys(t.colors?.dark ?? {}).length;
			if (!empty || !t.filename) continue;
			const full = await call(commands.loadTheme(t.filename), { source: "theme", silent: true }).catch(() => null);
			if (full?.cssContent) t.colors = withLegacy({ light: {}, dark: {} }, full.cssContent);
		}
		customThemes = [...list];
	});
	onDestroy(() => {
		document.documentElement.style.removeProperty("--chat-bg-scrim-alpha");
		document.documentElement.style.removeProperty("--phone-room-scrim-alpha-preview");
		document.documentElement.style.removeProperty("--phone-room-scrim-color-preview");
	});

	const mode = $derived(theme.dark ? "dark" : "light");
	const base = $derived(defaultColors(mode, theme.setting.grayTone ?? "slate", theme.accentId));
	const swatchColors = (c: { light?: ColorMap; dark?: ColorMap } | undefined): ColorMap => {
		const over = Object.fromEntries(Object.entries(c?.[mode] ?? {}).filter(([, v]) => v?.trim()));
		return { ...base, ...over };
	};
	const selected = $derived(theme.setting.selectTheme || "default");
	const hasBg = $derived(!!theme.setting.backgroundImage);

	const MESSAGE_STYLE_OPTIONS = $derived<{ value: MessageStyle; label: string }[]>([
		{ value: "document", label: $_("settings.themeSec.styleDocument") },
		{ value: "bubble", label: $_("settings.themeSec.styleBubble") },
		{ value: "messenger", label: $_("settings.themeSec.styleMessenger") },
	]);
	const FRAME_OPTIONS = $derived<{ value: AvatarFrameShape; label: string }[]>([
		{ value: "none", label: $_("settings.themeSec.frameNone") },
		{ value: "rect", label: $_("settings.themeSec.frameRect") },
		{ value: "square", label: $_("settings.themeSec.frameSquare") },
		{ value: "circle", label: $_("settings.themeSec.frameCircle") },
		{ value: "custom", label: $_("settings.themeSec.frameCustom") },
	]);
	const charFrame = $derived<AvatarFrameShape>(theme.setting.chat?.charAvatarFrame ?? "circle");
	const userFrame = $derived<AvatarFrameShape>(theme.setting.chat?.userAvatarFrame ?? "circle");
	const showAvatars = $derived(theme.setting.chat?.showAvatars ?? true);

	let bgScrimDraft = $state<string | null>(null);
	const bgScrimVal = () => bgScrimDraft ?? String(Math.round(Math.min(1, Math.max(0, theme.setting.backgroundOpacity ?? 0.35)) * 100));
	const setBgScrimDraft = (v: string) => {
		bgScrimDraft = v;
		const n = Number(v);
		if (!Number.isNaN(n)) {
			document.documentElement.style.setProperty("--chat-bg-scrim-alpha", String(Math.min(1, Math.max(0, n / 100))));
		}
	};
	async function commitBgScrim(v: string) {
		bgScrimDraft = null;
		document.documentElement.style.removeProperty("--chat-bg-scrim-alpha");
		const n = v.trim() === "" ? 35 : Math.min(100, Math.max(0, Number(v) || 0));
		await theme.update({ backgroundOpacity: n / 100 });
	}

	let roomScrimDraft = $state<string | null>(null);
	const roomScrimVal = () => roomScrimDraft ?? String(Math.round(Math.min(1, Math.max(0, roomOpacity)) * 100));
	const setRoomScrimDraft = (v: string) => {
		roomScrimDraft = v;
		const n = Number(v);
		if (!Number.isNaN(n)) {
			document.documentElement.style.setProperty("--phone-room-scrim-alpha-preview", String(Math.min(1, Math.max(0, n / 100))));
		}
	};
	async function commitRoomScrim(v: string) {
		roomScrimDraft = null;
		document.documentElement.style.removeProperty("--phone-room-scrim-alpha-preview");
		if (!liveConv) return;
		const n = v.trim() === "" ? 25 : Math.min(100, Math.max(0, Number(v) || 0));
		await library.patchMeta(liveConv.id, { phoneWallpaperOpacity: n / 100 });
	}
	function previewRoomScrimColor(c: string | null) {
		if (c) document.documentElement.style.setProperty("--phone-room-scrim-color-preview", c);
		else document.documentElement.style.removeProperty("--phone-room-scrim-color-preview");
	}
	async function commitRoomScrimColor(c: string | null) {
		document.documentElement.style.removeProperty("--phone-room-scrim-color-preview");
		if (!liveConv) return;
		await library.patchMeta(liveConv.id, { phoneWallpaperScrimColor: c });
	}

	async function pickRoomWallpaper(v: string | null) {
		if (!liveConv) return;
		await library.patchMeta(liveConv.id, { phoneWallpaper: v });
	}
	async function uploadRoomBackgrounds() {
		if (!liveConv) return;
		const paths = await pickFiles([{ name: $_("settings.more.imgFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], true);
		if (!paths.length) return;
		await theme.addBackgrounds(paths, false);
		const last = theme.setting.backgrounds?.at(-1);
		if (last) await library.patchMeta(liveConv.id, { phoneWallpaper: last });
	}
	async function removeRoomBackground(p: string) {
		await theme.removeBackground(p);
		if (liveConv && roomWallpaper === p) {
			await library.patchMeta(liveConv.id, { phoneWallpaper: null });
		}
	}

	async function uploadBackgrounds() {
		const paths = await pickFiles([{ name: $_("settings.more.imgFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], true);
		await theme.addBackgrounds(paths, true);
	}
	async function uploadFrame(target: "char" | "user") {
		const [p] = await pickFiles([{ name: $_("settings.more.picFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif", "svg"] }], false);
		if (p) await theme.uploadAvatarFrame(target, p);
	}
</script>

<div class="panel-body theme-panel" class:in-dialog={inDialog}>
	<section>
		<h4>{$_("settings.themeSec.mode")}</h4>
		<Segmented
			label={$_("settings.themeSec.mode")}
			value={theme.setting.mode}
			options={[
				{ value: "system", label: $_("settings.themeSec.modeSystem") },
				{ value: "light", label: $_("settings.themeSec.modeLight") },
				{ value: "dark", label: $_("settings.themeSec.modeDark") },
			]}
			onchange={(v) => theme.update({ mode: v })}
		/>
	</section>

	{#if isPhoneRoom}
		<section>
			<h4>
				<span>{$_("phoneUi.roomWallpaperGroup")}</span>
			</h4>
			<p class="room-hint">{$_("phoneUi.roomWallpaperHint")}</p>
			<BackgroundPicker
				label={$_("phoneUi.roomWallpaperGroup")}
				value={roomWallpaper}
				images={theme.setting.backgrounds ?? []}
				onpick={(v) => void pickRoomWallpaper(v)}
				onupload={() => void uploadRoomBackgrounds()}
				onremove={(p) => void removeRoomBackground(p)}
			/>
			{#if roomWallpaper}
				<div class="sub-ctrl">
					<Slider
						label={$_("settings.panels.bgScrimPct")}
						min={0}
						max={100}
						step={5}
						fallback={25}
						unsetLabel="25%"
						bind:value={roomScrimVal, setRoomScrimDraft}
						oncommit={commitRoomScrim}
					/>
				</div>
				<div class="sub-ctrl">
					<span class="sub-label">{$_("settings.themeSec.bgScrimColor")}</span>
					<ScrimColorPicker
						value={roomScrimColor}
						onpreview={previewRoomScrimColor}
						onchange={(c) => void commitRoomScrimColor(c)}
					/>
				</div>
			{/if}
		</section>

		<section>
			<h4>
				<span>{$_("phoneUi.stickerPacks")}</span>
			</h4>
			<StickerPackChoice value={roomMeta.phoneStickerPacks ?? null} onchange={(p) => liveConv && void library.patchMeta(liveConv.id, { phoneStickerPacks: p })} />
		</section>

		<section>
			<h4>
				<span>{$_("settings.themeSec.chatDisplayGroup")}</span>
			</h4>
			<div class="chat-opts">
				<div class="opt-row">
					<span>{$_("settings.themeSec.multiCharAvatars")}</span>
					<Switch checked={theme.setting.chat?.showMultiCharAvatars ?? false} label={$_("settings.themeSec.multiCharAvatars")} hideLabel onchange={(v) => theme.updateChat({ showMultiCharAvatars: v })} />
				</div>
			</div>
		</section>
	{:else}
		<section>
			<h4>
				<span>{$_("settings.themeSec.chatDisplayGroup")}</span>
				{#if !inDialog}
					<button type="button" class="open-settings" onclick={() => nav.go({ page: "settings", tab: "chat" })}>
						{$_("settings.panels.detailSettings")} <ExternalLink />
					</button>
				{/if}
			</h4>
			<div class="chat-opts">
				<div class="opt-block">
					<span class="sub-label">{$_("settings.themeSec.messageStyle")}</span>
					<Select
						value={theme.setting.chat?.messageStyle ?? "document"}
						options={MESSAGE_STYLE_OPTIONS}
						aria-label={$_("settings.themeSec.messageStyle")}
						onchange={(e) => theme.updateChat({ messageStyle: e.currentTarget.value as MessageStyle })}
					/>
				</div>
				<div class="opt-row">
					<span>{$_("settings.themeSec.showAvatars")}</span>
					<Switch checked={showAvatars} label={$_("settings.themeSec.showAvatars")} hideLabel onchange={(v) => theme.updateChat({ showAvatars: v })} />
				</div>
				{#if showAvatars}
					<div class="opt-block">
						<span class="sub-label">{$_("settings.themeSec.charFrame")}</span>
						<div class="frame-ctrl">
							{#if charFrame !== "none"}
								<Avatar
									name="C"
									size={26}
									shape={charFrame}
									frameSrc={charFrame === "custom" ? fileSrc(theme.setting.chat?.charAvatarFrameImage) : null}
								/>
							{/if}
							<Select
								value={charFrame}
								options={FRAME_OPTIONS}
								aria-label={$_("settings.themeSec.charFrame")}
								onchange={(e) => theme.updateChat({ charAvatarFrame: e.currentTarget.value as AvatarFrameShape })}
							/>
							{#if charFrame === "custom"}
								<Button size="sm" variant="secondary" onclick={() => uploadFrame("char")}>{#snippet icon()}<Upload />{/snippet}{theme.setting.chat?.charAvatarFrameImage ? $_("settings.themeSec.changeFrame") : $_("settings.themeSec.uploadFrame")}</Button>
							{/if}
						</div>
					</div>
					<div class="opt-block">
						<span class="sub-label">{$_("settings.themeSec.userFrame")}</span>
						<div class="frame-ctrl">
							{#if userFrame !== "none"}
								<Avatar
									name="U"
									size={26}
									shape={userFrame}
									frameSrc={userFrame === "custom" ? fileSrc(theme.setting.chat?.userAvatarFrameImage) : null}
								/>
							{/if}
							<Select
								value={userFrame}
								options={FRAME_OPTIONS}
								aria-label={$_("settings.themeSec.userFrame")}
								onchange={(e) => theme.updateChat({ userAvatarFrame: e.currentTarget.value as AvatarFrameShape })}
							/>
							{#if userFrame === "custom"}
								<Button size="sm" variant="secondary" onclick={() => uploadFrame("user")}>{#snippet icon()}<Upload />{/snippet}{theme.setting.chat?.userAvatarFrameImage ? $_("settings.themeSec.changeFrame") : $_("settings.themeSec.uploadFrame")}</Button>
							{/if}
						</div>
					</div>
				{/if}
				<div class="opt-row">
					<span>{$_("settings.themeSec.multiCharAvatars")}</span>
					<Switch checked={theme.setting.chat?.showMultiCharAvatars ?? false} label={$_("settings.themeSec.multiCharAvatars")} hideLabel onchange={(v) => theme.updateChat({ showMultiCharAvatars: v })} />
				</div>
				<div class="opt-row">
					<span>{$_("settings.themeSec.showTimestamps")}</span>
					<Switch checked={theme.setting.chat?.showTimestamps ?? true} label={$_("settings.themeSec.showTimestamps")} hideLabel onchange={(v) => theme.updateChat({ showTimestamps: v })} />
				</div>
				<div class="opt-row">
					<span>{$_("settings.themeSec.showModelName")}</span>
					<Switch checked={theme.setting.chat?.showModelName ?? false} label={$_("settings.themeSec.showModelName")} hideLabel onchange={(v) => theme.updateChat({ showModelName: v })} />
				</div>
				<div class="opt-row">
					<span>{$_("settings.themeSec.showTokens")}</span>
					<Switch checked={theme.setting.chat?.showTokens ?? false} label={$_("settings.themeSec.showTokens")} hideLabel onchange={(v) => theme.updateChat({ showTokens: v })} />
				</div>
			</div>
		</section>

		<section>
			<h4>
				<span>{$_("settings.themeSec.bgGroup")}</span>
			</h4>
			<BackgroundPicker
				label={$_("settings.panels.chatBg")}
				value={theme.setting.backgroundImage ?? null}
				images={theme.setting.backgrounds ?? []}
				onpick={(v) => theme.setBackground(v)}
				onupload={uploadBackgrounds}
				onremove={(p) => theme.removeBackground(p)}
			/>
			{#if hasBg}
				<div class="sub-ctrl">
					<Slider
						label={$_("settings.panels.bgScrimPct")}
						min={0}
						max={100}
						step={5}
						fallback={35}
						unsetLabel="35%"
						bind:value={bgScrimVal, setBgScrimDraft}
						oncommit={commitBgScrim}
					/>
				</div>
				<div class="sub-ctrl">
					<span class="sub-label">{$_("settings.themeSec.bgScrimColor")}</span>
					<ScrimColorPicker />
				</div>
			{/if}
		</section>
	{/if}

	<section>
		<h4>
			<span>{$_("settings.tabs.theme")}</span>
			{#if !inDialog}
				<button type="button" class="open-settings" onclick={() => nav.go({ page: "settings", tab: "theme" })}>
					{$_("settings.panels.detailSettings")} <ExternalLink />
				</button>
			{/if}
		</h4>
		<div class="theme-grid" role="radiogroup" aria-label={$_("settings.panels.selectThemeAria")}>
			{#each BUILTIN_THEMES as t (t.id)}
				{@const key = t.id === "default" ? "default" : `builtin:${t.id}`}
				<ThemeCard
					name={$_(`uiPolish.builtins.${t.id}`, { default: t.name })}
					colors={swatchColors(t.colors)}
					selected={selected === key}
					onselect={() => theme.update({ selectTheme: key })}
				/>
			{/each}
			{#each customThemes as t (t.filename ?? t.name)}
				{@const key = t.filename ?? "default"}
				<ThemeCard
					name={t.name}
					colors={swatchColors(t.colors)}
					selected={selected === key}
					onselect={() => theme.update({ selectTheme: key })}
				/>
			{/each}
		</div>
	</section>

	{#if !inDialog}
		<div class="foot">
			<Button size="sm" variant="secondary" onclick={() => nav.go({ page: "settings", tab: "theme" })}>
				{#snippet icon()}<ExternalLink />{/snippet}{$_("settings.panels.openAllThemeSettings")}
			</Button>
		</div>
	{/if}
</div>

<style>
	.theme-panel.in-dialog {
		padding: 0;
	}
	.room-hint {
		margin: -4px 0 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.chat-opts {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.opt-block {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.opt-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		min-height: 28px;
		font-size: var(--text-sm);
		color: var(--text);
	}
	.frame-ctrl {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		min-width: 0;
	}
	.frame-ctrl :global(.select) {
		flex: 1 1 110px;
		min-width: 0;
	}
	.frame-ctrl :global(.avatar),
	.frame-ctrl :global(.btn) {
		flex: none;
	}
	.sub-ctrl {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding-top: var(--space-2);
		border-top: 1px solid var(--border);
	}
	.sub-label {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.open-settings {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-text);
		font: inherit;
		font-size: var(--text-xs);
		font-weight: 500;
		cursor: pointer;
	}
	.open-settings:hover {
		text-decoration: underline;
	}
	.open-settings :global(svg) {
		width: 11px;
		height: 11px;
	}
	.theme-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(190px, 45%), 1fr));
		gap: var(--space-3);
		padding: var(--space-4) 0;
	}
	.foot {
		display: flex;
		justify-content: stretch;
	}
	.foot :global(button) {
		width: 100%;
		justify-content: center;
	}
</style>
