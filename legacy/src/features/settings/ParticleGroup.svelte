<script lang="ts">
	// 설정 → 대화 → 파티클 연출 (파티클 플러그인): 기본 종류·세기와 캐릭터별로 따로 고른 값.
	// 화면 꾸밈만 하고 AI·유료 호출은 없다. 기본은 끔
	import { Trash2 } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import type { ParticleChoice_Serialize as Choice, ParticleKind } from "$ipc/bindings";
	import { IconButton, Select } from "$shared/ui";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { library } from "$features/character/library.svelte";
	import { INTENSITIES, KINDS, defaultChoice, type Intensity } from "$shared/particles/model";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const setting = $derived(appSetting.value?.particles ?? { default: defaultChoice(), byCharacter: {} });
	const kindOptions = $derived(KINDS.map((k) => ({ value: k, label: $_(`settings.particles.kind.${k}`) })));
	const intensityOptions = $derived(INTENSITIES.map((i) => ({ value: i, label: $_(`settings.particles.intensity.${i}`) })));

	const overrides = $derived(
		Object.entries(setting.byCharacter)
			.map(([id, choice]) => ({ id, choice, name: library.character(id)?.name ?? id }))
			.sort((a, b) => a.name.localeCompare(b.name)),
	);
	const addable = $derived(
		library.characters
			.filter((c) => !(c.id in setting.byCharacter))
			.map((c) => ({ value: c.id, label: c.name }))
			.sort((a, b) => a.label.localeCompare(b.label)),
	);

	async function save(next: { default: Choice; byCharacter: Record<string, Choice> }) {
		await appSetting.update({ particles: next });
	}
	const setDefault = (patch: Partial<Choice>) => save({ ...setting, default: { ...setting.default, ...patch } });
	const setOverride = (id: string, patch: Partial<Choice>) => save({ ...setting, byCharacter: { ...setting.byCharacter, [id]: { ...setting.byCharacter[id], ...patch } } });
	function removeOverride(id: string) {
		const { [id]: _drop, ...rest } = setting.byCharacter;
		return save({ ...setting, byCharacter: rest });
	}
	const addOverride = (id: string) => save({ ...setting, byCharacter: { ...setting.byCharacter, [id]: { ...setting.default } } });
</script>

<Group title={$_("settings.particles.group")} help={$_("settings.particles.help")}>
	<Row label={$_("settings.particles.default")}>
		<div class="pair">
			<Select value={setting.default.kind} options={kindOptions} aria-label={$_("settings.particles.kindAria")} onchange={(e) => setDefault({ kind: e.currentTarget.value as ParticleKind })} />
			<Select value={setting.default.intensity} options={intensityOptions} aria-label={$_("settings.particles.intensityAria")} onchange={(e) => setDefault({ intensity: e.currentTarget.value as Intensity })} />
		</div>
	</Row>
	{#each overrides as o (o.id)}
		<Row label={o.name} nowrap>
			<div class="pair">
				<Select value={o.choice.kind} options={kindOptions} aria-label={$_("settings.particles.kindAria")} onchange={(e) => setOverride(o.id, { kind: e.currentTarget.value as ParticleKind })} />
				<Select value={o.choice.intensity} options={intensityOptions} aria-label={$_("settings.particles.intensityAria")} onchange={(e) => setOverride(o.id, { intensity: e.currentTarget.value as Intensity })} />
				<IconButton label={$_("settings.particles.removeAria", { values: { name: o.name } })} onclick={() => removeOverride(o.id)}><Trash2 /></IconButton>
			</div>
		</Row>
	{/each}
	{#if addable.length}
		<Row label={$_("settings.particles.addCharacter")} desc={$_("settings.particles.addCharacterDesc")}>
			<Select value="" options={addable} placeholder={$_("settings.particles.pickCharacter")} aria-label={$_("settings.particles.addCharacter")} onchange={(e) => e.currentTarget.value && void addOverride(e.currentTarget.value)} />
		</Row>
	{/if}
</Group>

<style>
	.pair {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
	}
	.pair :global(.select) {
		min-width: 110px;
	}
</style>
