<script lang="ts">
	import { onMount } from "svelte";
	import { _, locale } from "svelte-i18n";
	import type { TrashEntry_Serialize as TrashEntry } from "$/ipc/bindings";
	import { AVAILABLE_LOCALES, setAppLocale, type AppLocale } from "$/lib/utils/i18n";
	import { call, commands } from "$shared/ipc/client";
	import { Badge, Button, Select } from "$shared/ui";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	let trashItems = $state<TrashEntry[]>([]);
	let trashBusyId = $state<string | null>(null);

	async function loadTrash() {
		const list = await call(commands.listTrash(), { silent: true }).catch(() => null);
		if (Array.isArray(list)) trashItems = list;
	}

	async function handleRestoreTrash(id: string) {
		if (trashBusyId) return;
		trashBusyId = id;
		try {
			await call(commands.restoreTrash(id));
			await loadTrash();
		} finally {
			trashBusyId = null;
		}
	}

	async function handlePurgeTrash(id: string) {
		if (trashBusyId) return;
		trashBusyId = id;
		try {
			await call(commands.purgeTrash(id));
			await loadTrash();
		} finally {
			trashBusyId = null;
		}
	}

	onMount(() => {
		void appSetting.load();
		void loadTrash();
	});
	const s = $derived(appSetting.value);
	const LANGUAGE_LABELS: Record<string, string> = { ko: "한국어", en: "English" }; // i18n-ignore: language autonym
	function localeLabel(code: string): string {
		if (LANGUAGE_LABELS[code]) return LANGUAGE_LABELS[code];
		try {
			return new Intl.DisplayNames([code], { type: "language" }).of(code) ?? code;
		} catch {
			return code;
		}
	}
	const languageOptions = $derived(
		[...AVAILABLE_LOCALES]
			.sort((a, b) => (a === "ko" ? -1 : b === "ko" ? 1 : a === "en" ? -1 : b === "en" ? 1 : a.localeCompare(b)))
			.map((code) => ({ value: code, label: localeLabel(code) })),
	);
	const currentLocale = $derived.by<AppLocale>(() => {
		const raw = ($locale ?? "ko").toLowerCase();
		if (AVAILABLE_LOCALES.includes(raw)) return raw;
		const base = raw.split("-")[0];
		return AVAILABLE_LOCALES.includes(base) ? base : "ko";
	});
	async function handleLocaleChange(next: AppLocale) {
		await setAppLocale(next);
		await appSetting.update({ language: next }).catch(() => {});
	}
</script>

<Section title={$_("settings.general.title")} lead={$_("settings.general.lead")}>
	{#if s}
		<Group>
			<Row label={$_("settings.general.language")} desc={$_("settings.general.languageDesc")}>
				<Select
					value={currentLocale}
					options={languageOptions}
					aria-label={$_("settings.general.language")}
					onchange={(e) => void handleLocaleChange(e.currentTarget.value as AppLocale)}
				/>
			</Row>
		</Group>
		{#if trashItems.length > 0}
			<Group title="휴지통">
				<p class="trash-notice">
					영구 삭제 시 앱 목록과 검색에서 즉시 제거되며 DB 빈 공간은 덮어쓰기(secure_delete) 처리됩니다. 단, 마이그레이션 시 생성된 로컬 백업 파일에는 이전 기록이 남아 있을 수 있습니다.
				</p>
				{#each trashItems.filter((item) => !item.cascadeOf) as item (item.id)}
					<Row label={item.label || item.itemId} desc={`${item.kind} · 30일 후 휴지통에서 자동 정리`}>
						<div class="trash-actions">
							<Badge>{item.kind}</Badge>
							<Button
								size="sm"
								variant="ghost"
								disabled={trashBusyId === item.id}
								onclick={() => void handleRestoreTrash(item.id)}
							>
								복원
							</Button>
							<Button
								size="sm"
								variant="danger"
								disabled={trashBusyId === item.id}
								onclick={() => void handlePurgeTrash(item.id)}
							>
								영구 삭제
							</Button>
						</div>
					</Row>
				{/each}
			</Group>
		{/if}
	{/if}
</Section>

<style>
	.trash-actions {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.trash-notice {
		margin: 0 0 var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.5;
	}
</style>
