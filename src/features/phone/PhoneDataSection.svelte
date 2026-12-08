<script lang="ts">
	// 폰 전체 데이터 (M48-11): 지금 폰 주인의 메신저 대화·연락처 상태·SNS·화면 설정을 파일 하나로 내보내기·불러오기, 초기화(휴지통으로)
	import { _ } from "svelte-i18n";
	import { Button, HelpTip } from "$shared/ui";
	import { JSON_FILES, pickFiles, saveTo } from "$shared/ipc/dialog";
	import { call, commands } from "$shared/ipc/client";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library } from "$features/character/library.svelte";
	import type { Value } from "$ipc/bindings";
	import { phone, lookup, type PhoneProfileData } from "./phone.svelte";

	const src = { source: "phone" };
	let busy = $state(false);
	const owner = $derived(phone.prefs.owner);

	async function run(job: () => Promise<void>) {
		busy = true;
		try {
			await job();
		} finally {
			busy = false;
		}
	}

	const exportData = () =>
		run(async () => {
			const o = owner;
			if (!o) return;
			const prefs = JSON.parse(JSON.stringify({ wallpaper: phone.wallpaper, profiles: phone.prefs.profiles })) as Value;
			const name = `${lookup(o)?.name ?? "phone"}-phone.json`;
			const sum = await saveTo(name, [JSON_FILES], (path) => call(commands.exportPhoneData(path, o.kind, o.id, prefs), src));
			if (sum) toasts.success($_("phoneData.exported", { values: { chats: sum.chats, posts: sum.posts } }));
		});

	const importData = () =>
		run(async () => {
			const o = owner;
			const [path] = await pickFiles([JSON_FILES], false);
			if (!o || !path) return;
			const sum = await call(commands.importPhoneData(path, o.kind, o.id), src);
			const prefs = sum.prefs as { wallpaper?: string; profiles?: Record<string, PhoneProfileData> } | null;
			if (prefs?.wallpaper) phone.setWallpaper(prefs.wallpaper);
			if (prefs?.profiles) phone.prefs.profiles = { ...prefs.profiles, ...phone.prefs.profiles };
			await library.load();
			await Promise.all([phone.loadContacts(), phone.loadPreviews()]);
			toasts.success($_("phoneData.imported", { values: { chats: sum.chats, posts: sum.posts, skipped: sum.skipped } }));
		});

	const reset = () =>
		run(async () => {
			const o = owner;
			if (!o) return;
			const ok = await confirmAction({
				title: $_("phoneData.resetTitle"),
				message: $_("phoneData.resetMessage", { values: { name: lookup(o)?.name ?? "" } }),
				confirmLabel: $_("phoneData.reset"),
				danger: true,
			});
			if (!ok) return;
			const [chats, posts] = await call(commands.resetPhoneData(o.kind, o.id), src);
			await library.load();
			await phone.loadPreviews();
			toasts.success($_("phoneData.resetDone", { values: { chats, posts } }));
		});
</script>

{#if owner}
	<section>
		<h4>{$_("phoneData.heading")} <HelpTip text={$_("phoneData.hint")} /></h4>
		<div class="row">
			<Button size="sm" variant="secondary" disabled={busy} onclick={() => void exportData()}>{$_("phoneData.export")}</Button>
			<Button size="sm" variant="secondary" disabled={busy} onclick={() => void importData()}>{$_("phoneData.import")}</Button>
			<Button size="sm" variant="danger" disabled={busy} onclick={() => void reset()}>{$_("phoneData.reset")}</Button>
		</div>
	</section>
{/if}

<style>
	h4 {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
