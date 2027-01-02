<script lang="ts">
	import type { Phase1Store } from "$/dev/phase1Store.svelte";
	import { parseCsvIds } from "$/dev/phase1Store.svelte";
	import type { Phase2Store } from "$/dev/phase2Store.svelte";
	import type { Phase3Store } from "$/dev/phase3Store.svelte";
	import type { Phase4Store } from "$/dev/phase4Store.svelte";
	import LoreWarnings from "$/ui/LoreWarnings.svelte";

	let {
		phase1,
		phase2,
		phase3,
		phase4,
		disabled = false,
	}: {
		phase1: Phase1Store;
		phase2: Phase2Store;
		phase3?: Phase3Store;
		phase4?: Phase4Store;
		disabled?: boolean;
	} = $props();

	let storyId = $state("story-root");
	let channel = $state("scene");
	let profileId = $state("prof-fake-default");
	let requestId = $state("");
	let modelOverride = $state("");
	let speakerIdsRaw = $state("person-yuna");
	let audienceIdsRaw = $state("person-me, person-yuna");
	let userActorId = $state("person-me");
	let userMessageBody = $state("");
	let groupSecretFilter = $state(false);
	let temperatureMilli = $state("700");
	let thinkingLevel = $state("low");
	let swipeSeq = $state("1");
	let swipeIndex = $state(0);
	let auditSeq = $state("2");

	$effect(() => {
		if (phase1.activeStoryId && !phase1.stories.some(s => s.id === storyId)) {
			storyId = phase1.activeStoryId;
		}
	});

	$effect(() => {
		if (phase1.profiles.length > 0 && !phase1.profiles.some(p => p.id === profileId)) {
			profileId = phase1.profiles[0].id;
		}
	});

	function handleRefreshAll() {
		if (!storyId.trim()) return;
		phase2.activeStoryId = storyId.trim();
		void phase2.refreshHeldDrafts(storyId);
		void phase2.refreshCacheDiagnostics(storyId);
	}

	async function handleGenerate(e: SubmitEvent) {
		e.preventDefault();
		if (!storyId.trim() || !channel.trim() || !profileId.trim()) return;
		const reqId = requestId.trim() || `gen-${crypto.randomUUID()}`;
		const tempRaw = temperatureMilli.trim();
		const parsedTemp = tempRaw.length > 0 ? Number(tempRaw) : null;
		const started = await phase2.startGeneration({
			requestId: reqId,
			storyId,
			channel,
			profileId,
			modelOverride,
			speakerIds: parseCsvIds(speakerIdsRaw),
			audienceIds: parseCsvIds(audienceIdsRaw),
			userMessageBody,
			userActorId,
			groupSecretFilter,
			temperatureMilli: parsedTemp !== null && Number.isFinite(parsedTemp) ? Math.round(parsedTemp) : null,
			thinkingLevel,
		});
		if (started) {
			phase2.activeStoryId = storyId.trim();
		}
	}

	async function handleToggleResolved() {
		phase2.includeResolvedDrafts = !phase2.includeResolvedDrafts;
		await phase2.refreshHeldDrafts(storyId);
	}

	async function handleListModels() {
		if (!profileId.trim()) return;
		await phase2.listModels(profileId);
	}

	async function handlePreviewPrompt() {
		if (!phase3 || !storyId.trim() || !channel.trim() || !profileId.trim()) return;
		const reqId = requestId.trim() || `preview-${Date.now()}`;
		const tempRaw = temperatureMilli.trim();
		const parsedTemp = tempRaw.length > 0 ? Number(tempRaw) : null;
		await phase3.previewPrompt({
			requestId: reqId,
			storyId,
			channel,
			profileId,
			modelOverride,
			speakerIds: parseCsvIds(speakerIdsRaw),
			audienceIds: parseCsvIds(audienceIdsRaw),
			userMessageBody,
			userActorId,
			groupSecretFilter,
			temperatureMilli: parsedTemp !== null && Number.isFinite(parsedTemp) ? Math.round(parsedTemp) : null,
			thinkingLevel,
		});
	}

	async function handleSelectSwipe() {
		if (!phase3 || !storyId.trim() || !swipeSeq.trim()) return;
		await phase3.selectSwipe(storyId, swipeSeq, Number(swipeIndex));
		await phase1.refreshStoryState(storyId);
	}

	async function handleLoadUsedMemories() {
		if (!phase4 || !storyId.trim() || !auditSeq.trim()) return;
		await phase4.getUsedForEvent(storyId, auditSeq);
	}
</script>

<div class="tab-grid">
	{#if phase2.generateError}<p role="alert" class="error">{phase2.generateError}</p>{/if}
	{#if phase2.generateNotice}<p role="status">{phase2.generateNotice}</p>{/if}

	<div class="two-col">
		<section>
			<header>
				<h2>Chat (Generate)</h2>
				<button type="button" {disabled} onclick={handleRefreshAll}>Refresh Story Panels</button>
			</header>
			<form class="stack" onsubmit={handleGenerate}>
				<div class="row">
					<label class="field">
						<span>Story</span>
						<select aria-label="Generate story ID" bind:value={storyId} {disabled} onchange={handleRefreshAll}>
							{#each phase1.stories as story (story.id)}
								<option value={story.id}>{story.title} ({story.id})</option>
							{:else}
								<option value="story-root">story-root</option>
							{/each}
						</select>
					</label>
					<label class="field">
						<span>Channel</span>
						<input aria-label="Generate channel" placeholder="scene" bind:value={channel} {disabled} />
					</label>
					<label class="field">
						<span>Profile</span>
						<select aria-label="Generate profile ID" bind:value={profileId} {disabled}>
							{#each phase1.profiles as profile (profile.id)}
								<option value={profile.id}>{profile.id} ({profile.providerKind} · {profile.defaultModel})</option>
							{:else}
								<option value="prof-fake-default">prof-fake-default</option>
							{/each}
						</select>
					</label>
				</div>

				<div class="row">
					<label class="field">
						<span>Speaker IDs</span>
						<input aria-label="Generate speaker IDs" placeholder="person-yuna" bind:value={speakerIdsRaw} {disabled} />
					</label>
					<label class="field">
						<span>Audience IDs</span>
						<input aria-label="Generate audience IDs" placeholder="person-me, person-yuna" bind:value={audienceIdsRaw} {disabled} />
					</label>
					<label class="field">
						<span>User Actor ID</span>
						<input aria-label="Generate user actor ID" placeholder="person-me" bind:value={userActorId} {disabled} />
					</label>
				</div>

				<div class="row">
					<label class="field">
						<span>Model Override</span>
						<input
							aria-label="Generate model override"
							placeholder="gemini-3.8-flash (optional)"
							list="phase2-model-options"
							bind:value={modelOverride}
							{disabled}
						/>
						<datalist id="phase2-model-options">
							{#each phase2.models as model (model)}
								<option value={model}></option>
							{/each}
						</datalist>
					</label>
					<button type="button" disabled={disabled || phase2.modelsBusy} onclick={handleListModels}>List Models</button>
					<label class="field compact">
						<span>Temp (milli)</span>
						<input type="number" min="0" max="2000" aria-label="Generate temperatureMilli" bind:value={temperatureMilli} {disabled} />
					</label>
					<label class="field compact">
						<span>Thinking Level</span>
						<select aria-label="Generate thinkingLevel" bind:value={thinkingLevel} {disabled}>
							<option value="">(default)</option>
							<option value="low">low</option>
							<option value="medium">medium</option>
							<option value="high">high</option>
						</select>
					</label>
				</div>

				{#if phase2.modelsError}
					<small class="error">{phase2.modelsError}</small>
				{:else if phase2.models.length > 0}
					<small>Models for <code>{phase2.modelsProfileId}</code>: {phase2.models.join(", ")}</small>
				{/if}

				<div class="row">
					<input aria-label="Generate request ID" placeholder="Request ID (auto)" bind:value={requestId} {disabled} />
					<label class="check">
						<input type="checkbox" aria-label="Generate group secret filter" bind:checked={groupSecretFilter} {disabled} />
						groupSecretFilter
					</label>
				</div>

				<textarea
					rows="3"
					aria-label="User message body"
					placeholder="Enter user message (optional; tip: include [conflict] in mock mode to simulate a held draft)"
					bind:value={userMessageBody}
					{disabled}
				></textarea>

				<div class="row">
					<button type="submit" disabled={disabled || phase2.generateBusy}>Generate</button>
					{#if phase3}
						<button type="button" disabled={disabled || phase3.promptPreviewBusy} onclick={handlePreviewPrompt}>
							Preview Prompt (0-write)
						</button>
					{/if}
					<button
						type="button"
						disabled={disabled || !phase2.activeTask || !phase2.generating}
						onclick={() => phase2.cancelActiveGeneration()}
					>Cancel Generation</button>
				</div>
				{#if phase3}
					<div class="row">
						<small>Greeting Swipe:</small>
						<input class="swipe-num" aria-label="Generate swipe seq" placeholder="seq" bind:value={swipeSeq} {disabled} />
						<input type="number" min="0" class="swipe-num" aria-label="Generate swipe index" bind:value={swipeIndex} {disabled} />
						<button type="button" disabled={disabled || phase3.swipeBusy} onclick={handleSelectSwipe}>Select Swipe</button>
					</div>
					{#if phase3.swipeError}<small class="error">{phase3.swipeError}</small>{/if}
					{#if phase3.swipeNotice}<small>{phase3.swipeNotice}</small>{/if}
				{/if}
			</form>
		</section>

		<section>
			<header>
				<h2>Live Output & Outcome</h2>
				{#if phase2.activeTask}
					<span class="badge" data-state={phase2.activeTask.status}>{phase2.activeTask.status}</span>
				{/if}
			</header>
			{#if phase2.activeTask}
				<small>
					Task <code>{phase2.activeTask.id}</code> · req <code>{phase2.activeTask.requestId}</code> ·
					v{phase2.activeTask.version} · dedup={String(phase2.lastDeduplicated)}
				</small>
			{:else}
				<small>No generation task run yet.</small>
			{/if}

			<pre class="stream-box" aria-label="Streaming output">{phase2.streamingText || "Waiting for stream chunks…"}</pre>

			{#if phase2.lastOutcome}
				<dl class="metrics">
					<dt>outcome</dt><dd>{phase2.lastOutcome.outcome}</dd>
					{#if phase2.lastOutcome.outcome === "committed"}
						<dt>eventUid</dt><dd>{phase2.lastOutcome.eventUid}</dd>
						<dt>eventSeq</dt><dd>{phase2.lastOutcome.eventSeq}</dd>
					{:else}
						<dt>draftId</dt><dd>{phase2.lastOutcome.draftId}</dd>
						<dt>conflictReason</dt><dd>{phase2.lastOutcome.conflictReason}</dd>
					{/if}
					<dt>settledMicrousd</dt><dd>{phase2.lastOutcome.settledMicrousd}</dd>
					<dt>prefixHash</dt><dd>{phase2.lastOutcome.prefixHash}</dd>
				</dl>
			{/if}
		</section>
	</div>

	{#if phase3 && (phase3.promptPreview || phase3.promptPreviewError)}
		<section aria-label="Prompt Preview">
			<header>
				<h2>Prompt Preview (0-write)</h2>
				{#if phase3.promptPreview}
					<span class="badge" data-state={phase3.promptPreview.fallbackPresetUsed ? "failed" : "completed"}>
						fallbackPresetUsed={String(phase3.promptPreview.fallbackPresetUsed)}
					</span>
				{/if}
			</header>
			{#if phase3.promptPreviewError}<p role="alert" class="error">{phase3.promptPreviewError}</p>{/if}
			{#if phase3.promptPreview}
				<LoreWarnings preview={phase3.promptPreview} />
				<dl class="metrics">
					<dt>prefixHash</dt><dd>{phase3.promptPreview.prefixHash}</dd>
					<dt>cacheEpoch</dt><dd>{phase3.promptPreview.cacheEpoch}</dd>
					<dt>zone1HistoryCount</dt><dd>{phase3.promptPreview.zone1HistoryCount}</dd>
					<dt>triggeredConstantLoreCount</dt><dd>{phase3.promptPreview.triggeredConstantLoreCount}</dd>
					<dt>triggeredKeywordLoreCount</dt><dd>{phase3.promptPreview.triggeredKeywordLoreCount}</dd>
					<dt>fallbackPresetUsed</dt><dd>{String(phase3.promptPreview.fallbackPresetUsed)}</dd>
					<dt>minCacheTokens</dt><dd>{phase3.promptPreview.minCacheTokens}</dd>
					<dt>estimatedMicrousd</dt><dd>{phase3.promptPreview.estimatedMicrousd}</dd>
				</dl>
			{/if}
		</section>
	{/if}

	<section>
		<header>
			<h2>Held Drafts <small>{phase2.heldDrafts.length}</small></h2>
			<div class="row">
				<label class="check">
					<input type="checkbox" checked={phase2.includeResolvedDrafts} onchange={handleToggleResolved} {disabled} />
					Include resolved
				</label>
				<button type="button" disabled={disabled || phase2.draftsBusy} onclick={() => phase2.refreshHeldDrafts(storyId)}>Refresh Drafts</button>
			</div>
		</header>
		{#if phase2.draftsError}<p role="alert" class="error">{phase2.draftsError}</p>{/if}
		<ul class="compact-list">
			{#each phase2.heldDrafts as draft (draft.id)}
				<li>
					<div class="draft-meta">
						<code>{draft.id}</code>
						<span class="badge" data-state={draft.status}>{draft.status}</span>
						<span>{draft.conflictReason}</span>
						<small>#{draft.channel} · snapshotSeq={draft.snapshotSeq} → currentSeq={draft.currentSeq}</small>
						<div>{draft.content}</div>
					</div>
					<div class="row">
						<button
							type="button"
							disabled={disabled || phase2.draftsBusy || draft.status !== "pending"}
							onclick={() => phase2.resolveHeldDraft(draft.id, "commit_anyway")}
						>Commit Anyway</button>
						<button
							type="button"
							disabled={disabled || phase2.draftsBusy || draft.status !== "pending"}
							onclick={() => phase2.resolveHeldDraft(draft.id, "discard")}
						>Discard</button>
					</div>
				</li>
			{:else}
				<li><small>No held drafts for {storyId}</small></li>
			{/each}
		</ul>
	</section>

	<section>
		<header>
			<h2>Cache Diagnostics <small>{phase2.cacheDiagnostics.length}</small></h2>
			<button type="button" disabled={disabled || phase2.diagBusy} onclick={() => phase2.refreshCacheDiagnostics(storyId)}>Refresh Diagnostics</button>
		</header>
		{#if phase2.diagError}<p role="alert" class="error">{phase2.diagError}</p>{/if}
		<div class="scroll">
			<table>
				<thead>
					<tr>
						<th>epoch</th>
						<th>prefixHash</th>
						<th>prefixTokens</th>
						<th>dynamicTokens</th>
						<th>actualCachedTokens</th>
						<th>breakReason</th>
					</tr>
				</thead>
				<tbody>
					{#each phase2.cacheDiagnostics as row (row.id)}
						<tr>
							<td><code>{row.epoch}</code></td>
							<td><code class="hash" title={row.prefixHash}>{row.prefixHash.slice(0, 16)}…</code></td>
							<td>{row.prefixTokens}</td>
							<td>{row.dynamicTokens}</td>
							<td>{row.actualCachedTokens ?? "—"}</td>
							<td>{row.breakReason ?? "—"}</td>
						</tr>
					{:else}
						<tr><td colspan="6"><small>No cache diagnostics for {storyId}</small></td></tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>

	{#if phase4}
		<section aria-label="Used Memories Audit">
			<header>
				<h2>Used Memories (Audit) <small>{phase4.usedMemories.length}</small></h2>
				<div class="row">
					<input class="swipe-num" aria-label="Used memories event seq" placeholder="seq" bind:value={auditSeq} {disabled} />
					<button type="button" disabled={disabled || phase4.usedMemoriesBusy} onclick={handleLoadUsedMemories}>
						Used Memories (Audit)
					</button>
				</div>
			</header>
			{#if phase4.usedMemoriesError}<p role="alert" class="error">{phase4.usedMemoriesError}</p>{/if}
			<ul class="compact-list">
				{#each phase4.usedMemories as ref (ref.position)}
					<li>
						<div class="draft-meta">
							<div>
								<code>#{ref.position}</code>
								<span class="badge">{ref.memoryKind}</span>
								<code>{ref.memoryId}</code>
								<small>{ref.storyDate}</small>
							</div>
							<div>{ref.label}</div>
						</div>
					</li>
				{:else}
					<li><small>No used memories recorded for seq {phase4.usedMemoriesSeq || auditSeq}</small></li>
				{/each}
			</ul>
		</section>
	{/if}
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1.2fr 1fr; gap: 12px; min-width: 0; }
	.stack { display: grid; gap: 10px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small, dt, th { font-size: 12px; color: #a4afc4; }
	.field { display: grid; gap: 3px; flex: 1; min-width: 120px; font-size: 12px; color: #a4afc4; }
	.field.compact { flex: 0 1 110px; min-width: 90px; }
	.swipe-num { width: 72px; flex: 0 0 72px; }
	.check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: #a4afc4; }
	input:not([type="checkbox"]), select, textarea, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select, textarea { background: #12151d; min-width: 0; }
	textarea { width: 100%; box-sizing: border-box; resize: vertical; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled { opacity: 0.5; }
	.stream-box {
		margin: 8px 0;
		padding: 10px;
		min-height: 92px;
		max-height: 220px;
		overflow: auto;
		background: #12151d;
		border: 1px solid #303542;
		border-radius: 6px;
		white-space: pre-wrap;
		font: 12px/1.55 ui-monospace, Consolas, monospace;
	}
	.metrics { display: grid; grid-template-columns: auto 1fr; gap: 4px 12px; margin: 0; font: 12px/1.5 ui-monospace, Consolas, monospace; }
	.metrics dd { margin: 0; overflow-wrap: anywhere; }
	.compact-list { list-style: none; padding: 8px; margin: 0; background: #12151d; border-radius: 6px; display: grid; gap: 8px; }
	.compact-list li { display: flex; justify-content: space-between; align-items: center; gap: 10px; font-size: 12px; flex-wrap: wrap; }
	.draft-meta { display: grid; gap: 3px; flex: 1; min-width: 220px; }
	.badge { display: inline-block; padding: 2px 7px; border-radius: 5px; background: #2a303c; color: #a4afc4; font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
	.badge[data-state="completed"], .badge[data-state="committed"] { color: #70e0b5; background: #183630; }
	.badge[data-state="running"], .badge[data-state="pending"] { color: #91c1ff; background: #1c3556; }
	.badge[data-state="failed"], .badge[data-state="discarded"] { color: #ff9c9c; }
	.scroll { overflow: auto; max-height: 300px; }
	table { border-collapse: collapse; width: 100%; text-align: left; min-width: 640px; font-size: 12px; }
	th, td { padding: 7px 9px; border-bottom: 1px solid #303542; }
	th { position: sticky; top: 0; background: #212632; font-weight: 400; }
	.hash { font-family: ui-monospace, Consolas, monospace; }
	.error { color: #ff9c9c; margin: 6px 0 0; }
	p[role="status"] { color: #91c1ff; margin: 0; }
	@media (max-width: 900px) { .two-col { grid-template-columns: 1fr; } }
</style>
