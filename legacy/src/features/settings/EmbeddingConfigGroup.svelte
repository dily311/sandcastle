<script lang="ts">
	// 공용 임베딩 공급자 설정 (5-P-9, ADR-042):
	// memory(원문 검색)와 memory_graph(구조화 기억 그래프)가 플러그인 종속성 없이 동일한 임베딩 설정을 편집할 수 있도록 분리했다.
	import { _ } from "svelte-i18n";
	import { Input, Select } from "$shared/ui";
	import { library } from "$features/character/library.svelte";
	import Row from "./Row.svelte";
	import { apiOptions, current, orNull, save } from "./pluginSettingForm.svelte";
	import { embeddingModelInfo, embeddingModelsFor } from "./providers";

	let { idPrefix = "embed" }: { idPrefix?: string } = $props();

	const cur = $derived(current());
	const embedProfile = $derived(library.apis.find((a) => a.id === cur?.memory.apiProfileId));
	const embedChoices = $derived(embeddingModelsFor(embedProfile?.provider));
	const embedInfo = $derived(embeddingModelInfo(cur?.memory.model ?? ""));
	const nf = (n: number) => n.toLocaleString();
	const int = (v: string, min: number, fallback: number) => Math.max(min, Math.floor(Number(v)) || fallback);

	const embedFacts = $derived(
		embedInfo
			? [
					embedInfo.dimensions ? $_("settings.more.embedDefaultDim", { values: { dim: nf(embedInfo.dimensions) } }) : "",
					embedInfo.maxInputTokens ? $_("settings.more.embedMaxInput", { values: { tokens: nf(embedInfo.maxInputTokens) } }) : "",
					embedInfo.price != null ? $_("settings.more.embedPrice", { values: { price: embedInfo.price } }) : "",
				]
					.filter(Boolean)
					.join(" · ")
			: "",
	);
	const listId = $derived(`${idPrefix}-embed-models`);
</script>

{#if cur}
	<Row label={$_("settings.memorySec.embedApi")} desc={$_("settings.memorySec.embedApiDesc")}>
		<Select
			value={cur.memory.apiProfileId ?? ""}
			options={apiOptions($_("settings.chatSec.notSelected"))}
			onchange={(e) => save("memory", { apiProfileId: orNull(e.currentTarget.value) })}
		/>
	</Row>
	<Row label={$_("settings.memorySec.modelName")} desc={embedFacts || $_("settings.memorySec.modelPlaceholder")}>
		<Input
			value={cur.memory.model}
			list={listId}
			placeholder={$_("settings.memorySec.modelPlaceholder")}
			onchange={(e) => save("memory", { model: e.currentTarget.value.trim() })}
		/>
		<datalist id={listId}>
			{#each embedChoices as m (m.modelId)}<option value={m.modelId} label={m.label}></option>{/each}
		</datalist>
	</Row>
	<Row
		label={$_("settings.memorySec.dimensions")}
		desc={embedInfo
			? embedInfo.adjustable
				? `(${embedInfo.supportedDimensions ? embedInfo.supportedDimensions.map(nf).join(" · ") : ""})`
				: ""
			: ""}
	>
		<Input
			type="number"
			min="1"
			placeholder={embedInfo?.dimensions ? String(embedInfo.dimensions) : ""}
			value={cur.memory.dimensions ? String(cur.memory.dimensions) : ""}
			onchange={(e) => save("memory", { dimensions: e.currentTarget.value ? int(e.currentTarget.value, 1, 768) : null })}
		/>
	</Row>
	<Row label={$_("settings.memorySec.prefix")} desc={$_("settings.memorySec.prefixDesc")}>
		<div class="pair">
			<Input value={cur.memory.docPrefix} placeholder="passage: " onchange={(e) => save("memory", { docPrefix: e.currentTarget.value })} />
			<Input value={cur.memory.queryPrefix} placeholder="query: " onchange={(e) => save("memory", { queryPrefix: e.currentTarget.value })} />
		</div>
	</Row>
{/if}

<style>
	.pair {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
</style>
