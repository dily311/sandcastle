<script lang="ts">
	// 폰 데이터 (M48-11, M49): 전역 폰(지금 폰 주인) 또는 대화방 폰(host)의 메신저 대화·SNS·화면 설정을 파일 하나로
	// 내보내기·불러오기, 초기화(휴지통으로). SNS 피드 하나만 옮기기도 여기서 (앱을 골라서)
	import { _ } from "svelte-i18n";
	import { Button, HelpTip, Select } from "$shared/ui";
	import { JSON_FILES, pickFiles, saveTo } from "$shared/ipc/dialog";
	import { call, commands } from "$shared/ipc/client";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library } from "$features/character/library.svelte";
	import type { Value } from "$ipc/bindings";
	import { phone, lookup, type PhoneProfileData } from "./phone.svelte";
	import { snsFeed, type SnsAppId } from "./sns/feed.svelte";

	/** 대화방 폰이면 그 대화방 id */
	let { host = null }: { host?: string | null } = $props();

	const src = { source: "phone" };
	let busy = $state(false);
	let app = $state<SnsAppId>("instagram");
	const appOptions = $derived<{ value: SnsAppId; label: string }[]>([
		{ value: "instagram", label: $_("phoneSns.appName") },
		{ value: "x", label: $_("phoneX.appName") },
		{ value: "threadic", label: $_("phoneThreadic.appName") },
	]);

	/** 명령에 넘길 주인 (대화방 폰이면 그 대화방의 페르소나, 백엔드가 다시 정함) */
	const owner = $derived.by(() => {
		if (!host) return phone.prefs.owner;
		const conv = library.conversation(host);
		return conv ? { kind: "persona" as const, id: library.convPersonaId(conv) } : null;
	});
	const ownerName = $derived(host ? (library.conversation(host)?.title ?? "") : (lookup(phone.prefs.owner)?.name ?? ""));
	const fileBase = $derived((ownerName || "phone").replace(/[\\/:*?"<>|]/g, "_"));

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
			const raw = host ? { wallpaper: phone.roomWallpaper(host) } : { wallpaper: phone.wallpaper, profiles: phone.prefs.profiles };
			const prefs = JSON.parse(JSON.stringify(raw)) as Value;
			const sum = await saveTo(`${fileBase}-phone.json`, [JSON_FILES], (path) => call(commands.exportPhoneData(path, o.kind, o.id, host, prefs), src));
			if (sum) toasts.success($_("phoneData.exported", { values: { chats: sum.chats, posts: sum.posts } }));
		});

	const importData = () =>
		run(async () => {
			const o = owner;
			const [path] = await pickFiles([JSON_FILES], false);
			if (!o || !path) return;
			const sum = await call(commands.importPhoneData(path, o.kind, o.id, host), src);
			const prefs = sum.prefs as { wallpaper?: string; profiles?: Record<string, PhoneProfileData> } | null;
			if (host) {
				if (prefs?.wallpaper) phone.setRoomWallpaper(host, prefs.wallpaper);
			} else {
				if (prefs?.wallpaper) phone.setWallpaper(prefs.wallpaper);
				if (prefs?.profiles) phone.prefs.profiles = { ...prefs.profiles, ...phone.prefs.profiles };
			}
			await library.load();
			await Promise.all([phone.loadContacts(), phone.loadPreviews()]);
			await reloadFeed();
			toasts.success($_("phoneData.imported", { values: { chats: sum.chats, posts: sum.posts, skipped: sum.skipped } }));
		});

	const reset = () =>
		run(async () => {
			const o = owner;
			if (!o) return;
			const ok = await confirmAction({
				title: $_("phoneData.resetTitle"),
				message: $_("phoneData.resetMessage", { values: { name: ownerName } }),
				confirmLabel: $_("phoneData.reset"),
				danger: true,
			});
			if (!ok) return;
			const [chats, posts] = await call(commands.resetPhoneData(o.kind, o.id, host), src);
			await library.load();
			await phone.loadPreviews();
			await reloadFeed();
			toasts.success($_("phoneData.resetDone", { values: { chats, posts } }));
		});

	/** 열어 둔 SNS 피드가 이 폰 것이면 다시 읽기 */
	async function reloadFeed() {
		const f = snsFeed.owner;
		if (f && (f.host ?? null) === host) await snsFeed.load(f, snsFeed.app);
	}

	const exportFeed = () =>
		run(async () => {
			const o = owner;
			if (!o) return;
			const n = await saveTo(`${fileBase}-${app}.json`, [JSON_FILES], (path) => call(commands.exportSnsFeed(path, app, o.kind, o.id, host), { source: "sns" }));
			if (n !== null) toasts.success($_("phoneData.feedExported", { values: { count: n } }));
		});

	const importFeed = () =>
		run(async () => {
			const o = owner;
			const [path] = await pickFiles([JSON_FILES], false);
			if (!o || !path) return;
			const n = await call(commands.importSnsFeed(path, app, o.kind, o.id, host), { source: "sns" });
			await reloadFeed();
			toasts.success($_("phoneData.feedImported", { values: { count: n } }));
		});
</script>

{#if owner}
	<section class="phone-data">
		<h4>{$_("phoneData.heading")} <HelpTip text={host ? $_("phoneData.hintRoom") : $_("phoneData.hint")} /></h4>
		<div class="row">
			<Button size="sm" variant="secondary" disabled={busy} onclick={() => void exportData()}>{$_("phoneData.export")}</Button>
			<Button size="sm" variant="secondary" disabled={busy} onclick={() => void importData()}>{$_("phoneData.import")}</Button>
			<Button size="sm" variant="danger" disabled={busy} onclick={() => void reset()}>{$_("phoneData.reset")}</Button>
		</div>
		<div class="row feed">
			<span class="label">{$_("phoneData.feedOnly")}</span>
			<Select bind:value={app} options={appOptions} aria-label={$_("phoneData.feedOnly")} />
			<Button size="sm" variant="secondary" disabled={busy} onclick={() => void exportFeed()}>{$_("phoneData.feedExport")}</Button>
			<Button size="sm" variant="secondary" disabled={busy} onclick={() => void importFeed()}>{$_("phoneData.feedImport")}</Button>
		</div>
	</section>
{/if}

<style>
	.phone-data {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h4 {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin: 0;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
	}
	.label {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
