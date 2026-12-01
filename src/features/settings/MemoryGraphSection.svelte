<script lang="ts">
	// 기억 그래프 설정 탭 (5-P, ADR-042): memory·summary 플러그인과 독립적으로 설정한다.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import type { EmbeddingMode, LocalEmbedStatus } from "$ipc/bindings";
	import { Badge, Button, Input, Select, Switch } from "$shared/ui";
	import { library } from "$features/character/library.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import { chatApiOptions, current, ensureLoaded, orNull, save } from "./pluginSettingForm.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";

	const src = { source: "memory_graph" };
	let localStatus = $state<LocalEmbedStatus | null>(null);
	let rebuilding = $state(false);

	async function refreshLocalStatus() {
		localStatus = await call(commands.getLocalEmbeddingStatus(), { ...src, silent: true }).catch(() => null);
	}

	onMount(() => {
		ensureLoaded();
		void refreshLocalStatus();
	});

	const cur = $derived(current());
	const mg = $derived(cur?.memoryGraph ?? null);

	const modeOptions = $derived<{ value: EmbeddingMode; label: string }[]>([
		{ value: "remote_api_only", label: $_("settings.memoryGraphSec.modeRemote") },
		{ value: "local_embed_remote_extract", label: $_("settings.memoryGraphSec.modeHybrid") },
		{ value: "local_only", label: $_("settings.memoryGraphSec.modeLocal") },
	]);

	async function rebuildIndex() {
		if (rebuilding) return;
		rebuilding = true;
		try {
			const count = await call(commands.rebuildMemoryGraphIndex(), src);
			toasts.success($_("settings.memoryGraphSec.rebuildDone", { values: { count } }));
		} finally {
			rebuilding = false;
		}
	}
</script>

<Section title={$_("settings.memoryGraphSec.title")} lead={$_("settings.memoryGraphSec.lead")}>
	{#if mg}
		<Group title={$_("settings.memoryGraphSec.extractGroup")}>
			<Row label={$_("settings.memoryGraphSec.api")} desc={$_("settings.memoryGraphSec.apiDesc")}>
				<Select
					value={mg.apiProfileId ?? ""}
					options={chatApiOptions($_("settings.summarySec.chatApi"))}
					onchange={(e) => save("memoryGraph", { apiProfileId: orNull(e.currentTarget.value) })}
				/>
			</Row>
			{#if mg.apiProfileId}
				<Row label={$_("settings.memoryGraphSec.model")} desc={$_("settings.summarySec.modelDesc")}>
					<ModelPicker
						profile={library.apis.find((a) => a.id === mg.apiProfileId)}
						value={mg.model || null}
						onchange={(m) => save("memoryGraph", { model: m ?? "" })}
						label={$_("settings.memoryGraphSec.model")}
					/>
				</Row>
			{/if}
			<Row label={$_("settings.memoryGraphSec.confirmTail")} desc={$_("settings.memoryGraphSec.confirmTailDesc")}>
				<Input
					type="number"
					min="0"
					max="20"
					value={String(mg.confirmTail)}
					aria-label={$_("settings.memoryGraphSec.confirmTail")}
					onchange={(e) => save("memoryGraph", { confirmTail: Math.max(0, Math.min(20, Math.floor(Number(e.currentTarget.value)) || 0)) })}
				/>
			</Row>
			<Row label={$_("settings.memoryGraphSec.localSimple")} desc={$_("settings.memoryGraphSec.localSimpleDesc")} nowrap>
				<Switch checked={mg.localSimpleMode} label={$_("settings.memoryGraphSec.localSimple")} hideLabel onchange={(v) => save("memoryGraph", { localSimpleMode: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.memoryGraphSec.automationGroup")}>
			<Row label={$_("settings.memoryGraphSec.autoExtract")} desc={$_("settings.memoryGraphSec.autoExtractDesc")} nowrap>
				<Switch checked={mg.autoExtract} label={$_("settings.memoryGraphSec.autoExtract")} hideLabel onchange={(v) => save("memoryGraph", { autoExtract: v })} />
			</Row>
			<Row label={$_("settings.memoryGraphSec.autoPromote")} desc={$_("settings.memoryGraphSec.autoPromoteDesc")} nowrap>
				<Switch checked={mg.autoPromote} label={$_("settings.memoryGraphSec.autoPromote")} hideLabel onchange={(v) => save("memoryGraph", { autoPromote: v })} />
			</Row>
			<Row label={$_("settings.memoryGraphSec.autoDeleteSource")} desc={$_("settings.memoryGraphSec.autoDeleteSourceDesc")} nowrap>
				<Switch checked={mg.autoDeleteOnSourceDelete} label={$_("settings.memoryGraphSec.autoDeleteSource")} hideLabel onchange={(v) => save("memoryGraph", { autoDeleteOnSourceDelete: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.memoryGraphSec.embedGroup")}>
			<Row label={$_("settings.memoryGraphSec.embedMode")} desc={$_("settings.memoryGraphSec.embedModeDesc")}>
				<Select
					value={mg.embeddingMode}
					options={modeOptions}
					onchange={(e) => {
						save("memoryGraph", { embeddingMode: e.currentTarget.value as EmbeddingMode });
						void refreshLocalStatus();
					}}
				/>
			</Row>
			{#if localStatus}
				<Row label={$_("settings.memoryGraphSec.localStatus")} desc={localStatus.reason ?? localStatus.modelKey} nowrap>
					<Badge tone={localStatus.ready ? "success" : "neutral"}>
						{localStatus.ready ? $_("settings.memoryGraphSec.localReady") : $_("settings.memoryGraphSec.localNotReady")}
					</Badge>
				</Row>
			{/if}
			<Row label={$_("settings.memoryGraphSec.rebuild")} desc={$_("settings.memoryGraphSec.rebuildDesc")} nowrap>
				<Button size="sm" loading={rebuilding} onclick={rebuildIndex}>{$_("settings.memoryGraphSec.rebuildBtn")}</Button>
			</Row>
		</Group>
	{/if}
</Section>
