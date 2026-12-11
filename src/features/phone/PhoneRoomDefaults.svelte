<script lang="ts">
	// 메신저 설정: 이 폰 주인(지금 페르소나)이 새 대화방을 열 때 처음 넣을 배경화면·이모티콘 팩.
	// 이미 있는 대화방은 그대로 (대화방마다 바꾸기는 대화방 ≡ > 대화방 테마)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import type { PhoneRoomDefaults } from "$ipc/bindings";
	import { theme } from "$app/theme.svelte";
	import { pickFiles } from "$shared/ipc/dialog";
	import BackgroundPicker from "$shared/ui/BackgroundPicker.svelte";
	import { current, ensureLoaded, save } from "$features/settings/pluginSettingForm.svelte";
	import StickerPackChoice from "./StickerPackChoice.svelte";

	/** `key`: 폰 주인 "persona:<id>" / "character:<id>" */
	let { owner }: { owner: { key: string; name: string } } = $props();
	onMount(ensureLoaded);
	const plug = $derived(current());
	const value = $derived<PhoneRoomDefaults>(plug?.phone.roomDefaults?.[owner.key] ?? { wallpaper: null, stickerPacks: null });

	function set(patch: Partial<PhoneRoomDefaults>) {
		const all = { ...(plug?.phone.roomDefaults ?? {}) };
		const next = { ...value, ...patch };
		if (!next.wallpaper && next.stickerPacks == null) delete all[owner.key];
		else all[owner.key] = next;
		save("phone", { roomDefaults: all });
	}
	async function upload() {
		const paths = await pickFiles([{ name: $_("phoneExtra.imageFileLabel"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], true);
		if (!paths.length) return;
		await theme.addBackgrounds(paths, false);
		const last = theme.setting.backgrounds?.at(-1);
		if (last) set({ wallpaper: last });
	}
</script>

{#if plug}
	<section class="defaults">
		<h5>{$_("phoneUi.roomDefaultsHeading", { values: { name: owner.name } })}</h5>
		<p class="hint">{$_("phoneUi.roomDefaultsHint")}</p>
		<span class="label">{$_("phoneUi.roomWallpaperGroup")}</span>
		<BackgroundPicker label={$_("phoneUi.roomWallpaperGroup")} value={value.wallpaper ?? null} images={theme.setting.backgrounds ?? []} onpick={(v) => set({ wallpaper: v })} onupload={() => void upload()} />
		<span class="label">{$_("phoneUi.stickerPacks")}</span>
		<StickerPackChoice value={value.stickerPacks ?? null} onchange={(p) => set({ stickerPacks: p })} />
	</section>
{/if}

<style>
	.defaults {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h5 {
		margin: 0;
		font-size: var(--text-sm);
	}
	.hint {
		margin: 0;
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.label {
		margin-top: var(--space-1);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
