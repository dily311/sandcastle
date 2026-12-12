<script lang="ts">
	// 스케줄 (ADR-038 ①): 캐릭터마다 한 주 일과. 옵션 — 대화 중 AI가 일과를 고침, AI 일과 만들기 프롬프트
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Input, Switch } from "$shared/ui";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import PromptSlotEditor from "./PromptSlotEditor.svelte";
	import { current, ensureLoaded, save } from "./pluginSettingForm.svelte";

	onMount(ensureLoaded);
	const cur = $derived(current());

	// AI 일과 만들기 출력 한도 (백엔드 ScheduleSetting과 같은 범위)
	const DEFAULT_GEN_MAX = 20000;
	const MIN_GEN_MAX = 1000;
	const MAX_GEN_MAX = 128000;
	function setGenMax(v: string) {
		const n = Math.min(MAX_GEN_MAX, Math.max(MIN_GEN_MAX, Math.round(Number(v)) || DEFAULT_GEN_MAX));
		save("schedule", { genMaxTokens: n });
	}
</script>

<Section title={$_("settings.scheduleSec.title")} lead={$_("settings.scheduleSec.lead")}>
	{#if cur}
		<Group>
			<Row label={$_("settings.scheduleSec.aiEdit")} desc={$_("settings.scheduleSec.aiEditDesc")}>
				<Switch checked={!!cur.schedule?.aiEdit} label={$_("settings.scheduleSec.aiEdit")} hideLabel onchange={(v) => save("schedule", { aiEdit: v })} />
			</Row>
			<!-- AI가 약속을 기록 (5-O-6-3) -->
			<Row label={$_("settings.scheduleSec.aiAppointments")} desc={$_("settings.scheduleSec.aiAppointmentsDesc")}>
				<Switch checked={!!cur.schedule?.aiAppointments} label={$_("settings.scheduleSec.aiAppointments")} hideLabel onchange={(v) => save("schedule", { aiAppointments: v })} />
			</Row>
		</Group>
		<Group>
			<Row label={$_("settings.scheduleSec.genMaxTokens")} desc={$_("settings.scheduleSec.genMaxTokensDesc", { values: { min: MIN_GEN_MAX, max: MAX_GEN_MAX } })}>
				<Input type="number" min={MIN_GEN_MAX} max={MAX_GEN_MAX} step={1000} value={String(cur.schedule?.genMaxTokens ?? DEFAULT_GEN_MAX)} onchange={(e) => setGenMax(e.currentTarget.value)} aria-label={$_("settings.scheduleSec.genMaxTokens")} />
			</Row>
		</Group>
		<Group title={$_("settings.scheduleSec.promptGroup")}>
			<PromptSlotEditor key="schedule" desc={$_("settings.scheduleSec.promptDesc")} vars={"{{char}} · {{description}}"} />
		</Group>
		<Group title={$_("settings.scheduleSec.groupPromptGroup")}>
			<PromptSlotEditor key="scheduleGroup" desc={$_("settings.scheduleSec.groupPromptDesc")} vars={"{{world}} · {{characters}}"} />
		</Group>
	{/if}
</Section>
