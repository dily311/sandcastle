<script lang="ts">
	import { onMount } from "svelte";
	import type {
		StoryAssistantCertaintyV1 as Certainty,
		StoryAssistantEvidenceKindV1 as Kind,
		StoryAssistantEvidenceV1_Serialize as Evidence,
		StoryRecordV1_Serialize as Story,
	} from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import { useApp } from "$/app/state.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** Read-only Story Assistant: local retrieval, pre-send preview and an isolated, cited answer. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const assistant = app.assistant;
	const remote = $derived(app.transport.remote);

	let cutoffDraft = $state("");
	let queryInput = $state<HTMLInputElement>();

	const preview = $derived(assistant.preview);
	const search = $derived(assistant.searchResult);
	const answer = $derived(assistant.answer);
	const outcome = $derived(answer?.outcome ?? null);
	const items = $derived<Evidence[]>((search?.items ?? []) as Evidence[]);
	const cited = $derived<Evidence[]>(outcome?.kind === "answered" ? (outcome.citedEvidence as Evidence[]) : []);
	const shown = $derived<Evidence[]>(cited.length ? cited : items);
	const canSearch = $derived(!remote && !assistant.loading && !assistant.sending && assistant.question.trim().length > 0 && !!assistant.cutoffSeq);

	onMount(() => queryInput?.focus());

	const cost = (micro: string | null | undefined) => (micro ? (Number(micro) / 1_000_000).toFixed(4) : "?");
	const kindLabel = (kind: Kind) => t(`assistant.kind.${kind}`);
	const certaintyLabel = (c: Certainty) => t(`assistant.certainty.${c}`);

	function chip(query: string, withMemories: boolean) {
		assistant.question = query;
		assistant.setIncludeMemories(withMemories);
		void assistant.runSearch(query);
	}

	function jump(item: Evidence) {
		if (!item.eventUid || !item.eventRev) return;
		assistant.beginSourceJump();
		app.show(story.id, item.seq, "", null, { uid: item.eventUid, rev: item.eventRev });
	}

	function scrollTo(id: string) {
		document.getElementById(`assistant-src-${id}`)?.scrollIntoView({ behavior: "smooth", block: "center" });
	}
</script>

<div class="assistant" class:narrow={app.layout.narrow}>
	<header class="top">
		<Button onclick={() => app.closeAssistant()}><Icon name="back" small />{t("assistant.back")}</Button>
		<h1>{t("assistant.title")}</h1>
	</header>

	{#if remote}
		<EmptyState icon="hidden" title={t("assistant.title")} body={t("assistant.remoteDisabled")} />
	{:else}
		<section class="scope sc-edge">
			{#if assistant.cutoffSeq}
				<span class="meta"><b>{t("assistant.cutoffLabel")}</b> {search?.storyTitle ?? story.title}{#if search?.branchLabel} · {search.branchLabel}{/if}</span>
				<span class="meta">
					{t("assistant.cutoffAt", { number: String(search?.cutoffNumber ?? "?"), seq: assistant.cutoffSeq })}
					{#if assistant.cutoffSummary}· “{assistant.cutoffSummary}”{/if}
				</span>
			{:else}
				<span class="meta"><b>{t("assistant.cutoffUnknown")}</b></span>
				<form
					class="cutoff"
					onsubmit={e => {
						e.preventDefault();
						if (cutoffDraft.trim()) assistant.setCutoff(cutoffDraft.trim());
					}}
				>
					<input type="text" inputmode="numeric" aria-label={t("assistant.cutoffPlaceholder")} placeholder={t("assistant.cutoffPlaceholder")} bind:value={cutoffDraft} />
					<Button type="submit" disabled={!cutoffDraft.trim()}>{t("assistant.cutoffConfirm")}</Button>
				</form>
			{/if}
		</section>

		<div class="chips" role="group">
			<button type="button" class="chip sc-press" disabled={assistant.loading || assistant.sending} onclick={() => chip(t("assistant.chip.plotQuery"), true)}>{t("assistant.chip.plot")}</button>
			<button type="button" class="chip sc-press" disabled={assistant.loading || assistant.sending} onclick={() => chip(t("assistant.chip.promiseQuery"), true)}>{t("assistant.chip.promise")}</button>
			<button type="button" class="chip sc-press" disabled={assistant.loading || assistant.sending} onclick={() => chip(t("assistant.chip.memoryQuery"), true)}>{t("assistant.chip.memory")}</button>
			<button type="button" class="chip sc-press" disabled={assistant.loading || assistant.sending} onclick={() => chip(t("assistant.chip.sourceQuery"), false)}>{t("assistant.chip.source")}</button>
		</div>

		<form
			class="search-bar sc-edge"
			onsubmit={e => {
				e.preventDefault();
				if (canSearch) void assistant.runSearch();
			}}
		>
			<input
				bind:this={queryInput}
				disabled={assistant.loading || assistant.sending}
				type="text"
				aria-label={t("assistant.questionPlaceholder")}
				placeholder={t("assistant.questionPlaceholder")}
				bind:value={assistant.question}
				onkeydown={e => e.key === "Escape" && !e.isComposing && app.closeAssistant()}
			/>
			<label class="toggle">
				<input type="checkbox" disabled={assistant.loading || assistant.sending} checked={assistant.includeMemories} onchange={e => assistant.setIncludeMemories(e.currentTarget.checked)} />
				<span>{t("assistant.includeMemories")}</span>
			</label>
			<Button look="primary" type="submit" disabled={!canSearch}>
				<Icon name="search" small />{assistant.loading ? t("assistant.searching") : t("assistant.search")}
			</Button>
		</form>

		<div class="body">
			{#if !assistant.includeMemories}
				<p class="info" role="status">{t("assistant.proseOnlyNote")}</p>
			{/if}
			{#if assistant.error}
				<p class="warn" role="alert">{explain(assistant.error)}</p>
			{/if}

			{#if outcome}
				<section class="card sc-edge" aria-label={t("assistant.answerTitle")}>
					<h2>{t("assistant.answerTitle")}</h2>
					{#if outcome.kind === "answered"}
						<ul class="statements">
							{#each outcome.sentences as sentence, idx (idx)}
								<li>
									<span class="badge" data-certainty={sentence.certainty}>{certaintyLabel(sentence.certainty)}</span>
									<span class="text">{sentence.text}</span>
									{#each sentence.evidenceIds as id (id)}
										<button type="button" class="cite sc-press" onclick={() => scrollTo(id)}>[{id}]</button>
									{/each}
								</li>
							{/each}
						</ul>
						<small class="muted">
							{#if answer?.inputTokens != null && answer?.outputTokens != null}{t("assistant.tokensUsed", { input: String(answer.inputTokens), output: String(answer.outputTokens) })}{/if}
							{#if answer?.settledMicrousd} · {t("assistant.settled", { cost: cost(answer.settledMicrousd) })}{/if}
						</small>
					{:else if outcome.kind === "fallbackToSearch"}
						<p class="info" role="status">{t("assistant.fallbackNotice", { reason: outcome.reason })}</p>
					{:else}
						<p class="info" role="status">{t("assistant.staleNotice")}</p>
					{/if}
				</section>
			{/if}

			{#if search && !assistant.loading}
				{#if items.length === 0}
					<div class="card sc-edge">
						<p class="title">{t("assistant.empty")}</p>
						<div class="actions">
							{#if !assistant.includeMemories}
								<Button onclick={() => (assistant.setIncludeMemories(true), void assistant.runSearch())}>{t("assistant.emptyTryMemories")}</Button>
							{/if}
							<Button onclick={() => queryInput?.select()}>{t("assistant.emptyEditQuery")}</Button>
						</div>
					</div>
				{:else if assistant.includeMemories && preview && !outcome}
					<section class="card sc-edge" aria-label={t("assistant.previewTitle")}>
						<h2>{t("assistant.previewTitle")}</h2>
						<small class="muted">
							{t("assistant.previewCounts", {
								selected: String(preview.selectedCount),
								maxExcerpts: String(preview.maxExcerpts),
								tokens: String(preview.estimatedInputTokens),
								maxTokens: String(preview.maxInputTokens),
							})}
						</small>
						<div class="estimate">
							{#if preview.modelLabel}<span>{preview.modelLabel}</span>{/if}
							<b>{preview.priceUnknown ? "?" : t("assistant.previewCost", { cost: cost(preview.estimatedMicrousd) })}</b>
						</div>
						{#if preview.blockReason}<p class="warn" role="alert">{preview.blockReason}</p>{/if}
						<div class="actions">
							{#if assistant.sending}
								<Button look="danger" onclick={() => void assistant.cancelAnswer()}><Icon name="stop" small />{t("assistant.cancel")}</Button>
								<span class="muted" role="status">{t("assistant.sending")}</span>
							{:else}
								<Button look="primary" disabled={!preview.canSend || assistant.previewLoading} onclick={() => void assistant.startAnswer()}>
									<Icon name="ask" small />{t("assistant.send")}
								</Button>
							{/if}
						</div>
					</section>
				{/if}

				{#if shown.length}
					<section aria-label={t("assistant.sourcesHeading", { count: String(shown.length) })}>
						<h2>{cited.length ? t("assistant.citedSources") : t("assistant.sourcesHeading", { count: String(shown.length) })}</h2>
						<ul class="sources">
							{#each shown as item (item.id)}
								<li id="assistant-src-{item.id}" class="source sc-edge">
									<div class="source-head">
										{#if !cited.length && assistant.includeMemories}
											<label class="pick">
												<input
													type="checkbox"
													checked={assistant.selectedIds.includes(item.id)}
													disabled={assistant.sending || assistant.previewLoading}
													onchange={() => void assistant.toggleEvidence(item.id)}
												/>
												<span>[{item.id}]</span>
											</label>
										{:else}
											<span>[{item.id}]</span>
										{/if}
										<span class="kind">{kindLabel(item.kind)}</span>
										<span class="muted">
											{item.chapterTitle}{#if item.number} · #{item.number}{/if}{#if item.ownerName} · {item.ownerName}{:else if item.speakerName} · {item.speakerName}{/if}
										</span>
										{#if item.kind === "scene"}
											<Button onclick={() => jump(item)}>{t("assistant.viewSource")}</Button>
										{/if}
									</div>
									<p class="excerpt">{item.text}</p>
								</li>
							{/each}
						</ul>
					</section>
				{/if}
			{/if}
		</div>
	{/if}
</div>

<style>
	.assistant {
		--height-bar: calc(var(--space-32) + var(--space-8) + var(--safe-top));
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-10);
		width: 100%;
		max-width: calc(var(--width-story) + var(--space-page) * 2);
		min-height: 0;
		margin: 0 auto;
		padding: var(--height-bar) var(--space-page) var(--space-16);
	}
	.assistant.narrow {
		max-width: none;
		padding: var(--height-bar) var(--space-12) var(--space-12);
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-10);
	}
	h1 {
		margin: 0;
		font: var(--text-chapter);
		color: var(--color-text);
	}
	h2 {
		margin: 0;
		font: var(--text-section);
		color: var(--color-text);
	}
	.scope,
	.card {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.cutoff {
		display: flex;
		gap: var(--space-8);
		align-items: center;
	}
	.cutoff input,
	.search-bar input[type="text"] {
		flex: 1;
		min-width: 0;
		padding: var(--space-6) var(--space-8);
		border: 0;
		background: transparent;
		color: var(--color-text);
		font: var(--text-body);
		outline: 0;
	}
	.meta,
	.muted {
		margin: 0;
		font: var(--text-caption);
		color: var(--color-text-soft);
	}
	.meta b {
		color: var(--color-text);
		margin-right: var(--space-4);
	}
	.chips,
	.actions {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		flex-wrap: wrap;
	}
	.chip {
		padding: var(--space-4) var(--space-10);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-round);
		background-color: var(--color-field);
		color: var(--color-text);
		font: var(--text-caption-medium);
		cursor: pointer;
	}
	.search-bar {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		flex-wrap: wrap;
		padding: var(--space-8);
		border-radius: var(--radius-card);
		background-color: var(--color-field);
	}
	.search-bar input[type="text"] {
		min-width: 160px;
	}
	.toggle,
	.pick {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		font: var(--text-caption);
		color: var(--color-text-soft);
		cursor: pointer;
		white-space: nowrap;
	}
	.body {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-12);
		min-height: 0;
		overflow-y: auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
	}
	.info,
	.warn {
		margin: 0;
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		font: var(--text-caption-medium);
	}
	.info {
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
	}
	.warn {
		color: var(--color-danger-text);
	}
	.title {
		margin: 0;
		font: var(--text-body-medium);
		color: var(--color-text);
	}
	.estimate {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-body-medium);
		color: var(--color-text);
	}
	.statements,
	.sources {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.statements li {
		display: flex;
		align-items: baseline;
		gap: var(--space-6);
		flex-wrap: wrap;
		font: var(--text-body);
		color: var(--color-text);
	}
	.text {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.badge,
	.kind {
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-badge);
		font: var(--text-badge);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
	}
	.badge[data-certainty="fact"] {
		background-color: var(--color-green-soft);
		color: var(--color-green-text);
	}
	.badge[data-certainty="characterBelief"] {
		background-color: var(--color-purple-soft);
		color: var(--color-purple-text);
	}
	.badge[data-certainty="inference"] {
		background-color: var(--color-yellow-soft);
		color: var(--color-yellow-text);
	}
	.cite {
		padding: var(--space-2) var(--space-6);
		border: 0;
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
		font: var(--text-badge);
		cursor: pointer;
	}
	.source {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.source-head {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		flex-wrap: wrap;
	}
	.excerpt {
		margin: 0;
		font: var(--text-body);
		color: var(--color-text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
