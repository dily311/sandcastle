<script lang="ts">
	import type { BeliefSourceKindV1, MemoryItemKindV1, ShortTermKindV1, WorldFactKindV1 } from "$/lib/bindings";
	import { parseCsvIds, type Phase1Store } from "$/lib/phase1Store.svelte";
	import type { Phase4Store } from "$/lib/phase4Store.svelte";

	let {
		phase1,
		phase4,
		disabled = false,
	}: {
		phase1: Phase1Store;
		phase4?: Phase4Store;
		disabled?: boolean;
	} = $props();

	// Short-term note form
	let stKind = $state<ShortTermKindV1>("goal");
	let stKey = $state("");
	let stBody = $state("");
	let stOriginSeq = $state("1");
	let stWitnesses = $state("");

	// World fact form
	let wfKind = $state<WorldFactKindV1>("promise");
	let wfKey = $state("");
	let wfTitle = $state("");
	let wfDetail = $state("");
	let wfOriginSeq = $state("1");
	let wfWitnesses = $state("");

	// Belief form
	let belOwnerId = $state("person-yuna");
	let belTopicKey = $state("");
	let belValue = $state("");
	let belDetail = $state("");
	let belSourceKind = $state<BeliefSourceKindV1>("witnessed");
	let belOriginSeq = $state("1");
	let belIsPrivate = $state(false);

	let editTextById = $state<Record<string, string>>({});

	// Phase 4: Extraction / Compression / Watermark
	let p4Channel = $state("scene");
	let p4ProfileId = $state("prof-fake-default");
	let p4ExtStartSeq = $state("1");
	let p4ExtEndSeq = $state("5");
	let p4IncludeEpisode = $state(true);
	let p4CmpTier = $state(2);
	let p4CmpStartSeq = $state("1");
	let p4CmpEndSeq = $state("20");

	// Phase 4: Character Memories / Diary
	let p4ViewerIdsRaw = $state("person-yuna");
	let p4GroupSecretFilter = $state(false);
	let p4IncludeSuppressed = $state(false);
	let cmOwnerId = $state("person-yuna");
	let cmTopicKey = $state("");
	let cmSummary = $state("");
	let cmEmotion = $state("warm");
	let cmTension = $state("secret");
	let cmStoryDate = $state("2026-12-20");
	let cmOriginSeq = $state("2");
	let cmIsPrivate = $state(true);

	// Phase 4: Recall Preview
	let rpSpeakerIdsRaw = $state("person-yuna");
	let rpAudienceIdsRaw = $state("person-me, person-yuna");
	let rpChannel = $state("scene");
	let rpGroupSecretFilter = $state(false);
	let rpUserMessageBody = $state("What gift did we decide to buy for Minji?");
	let rpShortTermBudget = $state("1000");
	let rpRecalledBudget = $state("2000");

	function activeStory() {
		return phase1.activeStoryId || phase1.stories[0]?.id || "story-root";
	}

	function handleRefreshWatermark() {
		if (!phase4) return;
		void phase4.getWatermark(activeStory(), p4Channel);
	}

	async function handleStartExtract(e: SubmitEvent) {
		e.preventDefault();
		if (!phase4) return;
		await phase4.startExtract({
			requestId: `mem-ext-${crypto.randomUUID()}`,
			storyId: activeStory(),
			channel: p4Channel,
			profileId: p4ProfileId,
			modelOverride: null,
			startSeq: p4ExtStartSeq,
			endSeq: p4ExtEndSeq,
			includeEpisode: p4IncludeEpisode,
		});
	}

	async function handleStartCompress(e: SubmitEvent) {
		e.preventDefault();
		if (!phase4) return;
		await phase4.startCompress({
			requestId: `mem-cmp-${crypto.randomUUID()}`,
			storyId: activeStory(),
			channel: p4Channel,
			tier: Number(p4CmpTier),
			startSeq: p4CmpStartSeq,
			endSeq: p4CmpEndSeq,
			profileId: p4ProfileId,
			modelOverride: null,
			titleHint: null,
		});
	}

	async function handleUpsertCharacterMemory(e: SubmitEvent) {
		e.preventDefault();
		if (!phase4 || !cmTopicKey.trim() || !cmSummary.trim()) return;
		const saved = await phase4.upsertCharacterMemory({
			storyId: activeStory(),
			ownerId: cmOwnerId,
			topicKey: cmTopicKey,
			summary: cmSummary,
			emotion: cmEmotion,
			tension: cmTension,
			storyDate: cmStoryDate,
			originSeq: cmOriginSeq,
			isPrivate: cmIsPrivate,
		});
		if (saved) {
			cmTopicKey = "";
			cmSummary = "";
			await phase4.listCharacterMemories(
				activeStory(),
				parseCsvIds(p4ViewerIdsRaw),
				p4GroupSecretFilter,
				p4IncludeSuppressed,
			);
		}
	}

	function handleLoadCharacterMemories() {
		if (!phase4) return;
		void phase4.listCharacterMemories(
			activeStory(),
			parseCsvIds(p4ViewerIdsRaw),
			p4GroupSecretFilter,
			p4IncludeSuppressed,
		);
	}

	function handleLoadSummaries() {
		if (!phase4) return;
		void phase4.listSummaries(
			activeStory(),
			parseCsvIds(p4ViewerIdsRaw),
			p4IncludeSuppressed,
		);
	}

	async function handleRecallPreview(e: SubmitEvent) {
		e.preventDefault();
		if (!phase4) return;
		const stRaw = rpShortTermBudget.trim();
		const rcRaw = rpRecalledBudget.trim();
		await phase4.previewRecall({
			storyId: activeStory(),
			channel: rpChannel,
			speakerIds: parseCsvIds(rpSpeakerIdsRaw),
			audienceIds: parseCsvIds(rpAudienceIdsRaw),
			groupSecretFilter: rpGroupSecretFilter,
			requestId: null,
			userMessageBody: rpUserMessageBody,
			shortTermBudgetTokens: stRaw ? Math.max(0, Number(stRaw) || 0) : null,
			recalledBudgetTokens: rcRaw ? Math.max(0, Number(rcRaw) || 0) : null,
			profileId: null,
		});
	}

	async function handleAddShortTerm(e: SubmitEvent) {
		e.preventDefault();
		if (!phase1.activeStoryId || !stKey.trim() || !stBody.trim()) return;
		const created = await phase1.upsertShortTerm({
			storyId: phase1.activeStoryId,
			kind: stKind,
			noteKey: stKey,
			body: stBody,
			originSeq: stOriginSeq,
			witnessIds: parseCsvIds(stWitnesses),
		});
		if (created) { stKey = ""; stBody = ""; }
	}

	async function handleAddWorldFact(e: SubmitEvent) {
		e.preventDefault();
		if (!phase1.activeStoryId || !wfKey.trim() || !wfTitle.trim()) return;
		const created = await phase1.upsertWorldFact({
			storyId: phase1.activeStoryId,
			kind: wfKind,
			factKey: wfKey,
			title: wfTitle,
			detail: wfDetail,
			originSeq: wfOriginSeq,
			witnessIds: parseCsvIds(wfWitnesses),
		});
		if (created) { wfKey = ""; wfTitle = ""; wfDetail = ""; }
	}

	async function handleAddBelief(e: SubmitEvent) {
		e.preventDefault();
		if (!phase1.activeStoryId || !belTopicKey.trim() || !belValue.trim()) return;
		const created = await phase1.upsertBelief({
			storyId: phase1.activeStoryId,
			ownerId: belOwnerId,
			topicKey: belTopicKey,
			value: belValue,
			detail: belDetail,
			sourceKind: belSourceKind,
			originSeq: belOriginSeq,
			isPrivate: belIsPrivate,
		});
		if (created) { belTopicKey = ""; belValue = ""; belDetail = ""; }
	}

	function mutate(kind: MemoryItemKindV1, id: string, action: "pin" | "unpin" | "suppress" | "unsuppress") {
		if (!phase1.activeStoryId) return;
		void phase1.mutateMemoryItem(phase1.activeStoryId, kind, id, { action });
	}

	function editItem(kind: MemoryItemKindV1, id: string, fallback: string) {
		if (!phase1.activeStoryId) return;
		void phase1.mutateMemoryItem(phase1.activeStoryId, kind, id, { action: "edit", text: editTextById[id] ?? fallback });
	}
</script>

<div class="tab-grid">
	{#if phase1.memoryError}<p role="alert" class="error">{phase1.memoryError}</p>{/if}
	{#if phase1.memoryNotice}<p role="status">{phase1.memoryNotice}</p>{/if}

	<section>
		<header>
			<h2>Memory Query Controls <small>rev {phase1.memorySnapshot?.revision ?? "—"}</small></h2>
			<div class="row">
				<select aria-label="Memory story" bind:value={phase1.activeStoryId} onchange={() => phase1.refreshMemory(phase1.activeStoryId)}>
					{#each phase1.stories as story (story.id)}
						<option value={story.id}>{story.title} ({story.id})</option>
					{/each}
				</select>
				<input aria-label="Memory viewer IDs" placeholder="viewerIds (csv)" bind:value={phase1.memoryViewerFilter} />
				<label><input type="checkbox" bind:checked={phase1.groupSecretFilter} onchange={() => phase1.refreshMemory()} /> Group secret filter</label>
				<label><input type="checkbox" bind:checked={phase1.includeInactiveMemory} onchange={() => phase1.refreshMemory()} /> Include inactive</label>
				<button type="button" onclick={() => phase1.refreshMemory()}>Refresh Memory</button>
			</div>
		</header>
		<div class="three-col">
			<form class="stack" onsubmit={handleAddShortTerm}>
				<h3>Upsert Short-Term Note</h3>
				<div class="row">
					<select aria-label="Short-term kind" bind:value={stKind} {disabled}>
						<option value="intent">intent</option>
						<option value="goal">goal</option>
						<option value="rule">rule</option>
						<option value="turn">turn</option>
					</select>
					<input aria-label="Short-term key" placeholder="noteKey" bind:value={stKey} {disabled} />
					<input aria-label="Short-term originSeq" placeholder="originSeq" bind:value={stOriginSeq} {disabled} />
				</div>
				<input aria-label="Short-term body" placeholder="body" bind:value={stBody} {disabled} />
				<input aria-label="Short-term witnessIds" placeholder="witnessIds (csv)" bind:value={stWitnesses} {disabled} />
				<button type="submit" disabled={disabled || !phase1.activeStoryId}>Upsert Note</button>
			</form>

			<form class="stack" onsubmit={handleAddWorldFact}>
				<h3>Upsert World Fact</h3>
				<div class="row">
					<select aria-label="World fact kind" bind:value={wfKind} {disabled}>
						<option value="event">event</option>
						<option value="place">place</option>
						<option value="item">item</option>
						<option value="promise">promise</option>
					</select>
					<input aria-label="World fact key" placeholder="factKey" bind:value={wfKey} {disabled} />
					<input aria-label="World fact originSeq" placeholder="originSeq" bind:value={wfOriginSeq} {disabled} />
				</div>
				<input aria-label="World fact title" placeholder="title" bind:value={wfTitle} {disabled} />
				<input aria-label="World fact detail" placeholder="detail" bind:value={wfDetail} {disabled} />
				<input aria-label="World fact witnessIds" placeholder="witnessIds (csv)" bind:value={wfWitnesses} {disabled} />
				<button type="submit" disabled={disabled || !phase1.activeStoryId}>Upsert Fact</button>
			</form>

			<form class="stack" onsubmit={handleAddBelief}>
				<h3>Upsert Character Belief</h3>
				<div class="row">
					<input aria-label="Belief ownerId" placeholder="ownerId" bind:value={belOwnerId} {disabled} />
					<input aria-label="Belief topicKey" placeholder="topicKey" bind:value={belTopicKey} {disabled} />
					<input aria-label="Belief originSeq" placeholder="originSeq" bind:value={belOriginSeq} {disabled} />
				</div>
				<div class="row">
					<input aria-label="Belief value" placeholder="value" bind:value={belValue} {disabled} />
					<select aria-label="Belief sourceKind" bind:value={belSourceKind} {disabled}>
						<option value="witnessed">witnessed</option>
						<option value="heard">heard</option>
						<option value="inferred">inferred</option>
						<option value="user">user</option>
					</select>
				</div>
				<input aria-label="Belief detail" placeholder="detail (private provenance)" bind:value={belDetail} {disabled} />
				<label><input type="checkbox" bind:checked={belIsPrivate} {disabled} /> Private belief</label>
				<button type="submit" disabled={disabled || !phase1.activeStoryId}>Upsert Belief</button>
			</form>
		</div>
	</section>

	{#if phase1.memorySnapshot}
		<div class="two-col">
			<section>
				<header><h2>Short-Term Notes <small>{phase1.memorySnapshot.shortTermNotes.length}</small></h2></header>
				<ul class="compact-list">
					{#each phase1.memorySnapshot.shortTermNotes as note (note.id)}
						<li>
							<div>
								<code>{note.id}</code> [{note.kind}:{note.noteKey}] <b>{note.status}</b>
								{#if note.pinned}<span class="pill">pinned</span>{/if}
								{#if note.suppressed}<span class="pill warn">suppressed</span>{/if}
								{#if note.userOverride}<span class="pill">override</span>{/if}
								<div>{note.body}</div>
								<small>origin #{note.originSeq} · witnesses [{note.witnessIds.join(", ")}]</small>
							</div>
							<div class="row">
								<input placeholder="Edit text" value={editTextById[note.id] ?? ""} oninput={e => { editTextById[note.id] = e.currentTarget.value; }} {disabled} />
								<button type="button" {disabled} onclick={() => editItem("short_term_note", note.id, note.body)}>Edit</button>
								<button type="button" {disabled} onclick={() => mutate("short_term_note", note.id, note.pinned ? "unpin" : "pin")}>{note.pinned ? "Unpin" : "Pin"}</button>
								<button type="button" {disabled} onclick={() => mutate("short_term_note", note.id, note.suppressed ? "unsuppress" : "suppress")}>{note.suppressed ? "Unsuppress" : "Suppress"}</button>
							</div>
						</li>
					{:else}
						<li><small>No short-term notes</small></li>
					{/each}
				</ul>
			</section>

			<section>
				<header><h2>World Facts <small>{phase1.memorySnapshot.worldFacts.length}</small></h2></header>
				<ul class="compact-list">
					{#each phase1.memorySnapshot.worldFacts as fact (fact.id)}
						<li>
							<div>
								<code>{fact.id}</code> [{fact.kind}:{fact.factKey}] <b>{fact.status}</b>
								{#if fact.pinned}<span class="pill">pinned</span>{/if}
								{#if fact.suppressed}<span class="pill warn">suppressed</span>{/if}
								{#if fact.userOverride}<span class="pill">override</span>{/if}
								<div>{fact.title} — {fact.detail}</div>
								<small>origin #{fact.originSeq} · witnesses [{fact.witnessIds.join(", ")}]</small>
							</div>
							<div class="row">
								<input placeholder="Edit detail" value={editTextById[fact.id] ?? ""} oninput={e => { editTextById[fact.id] = e.currentTarget.value; }} {disabled} />
								<button type="button" {disabled} onclick={() => editItem("world_fact", fact.id, fact.detail)}>Edit</button>
								<button type="button" {disabled} onclick={() => mutate("world_fact", fact.id, fact.pinned ? "unpin" : "pin")}>{fact.pinned ? "Unpin" : "Pin"}</button>
								<button type="button" {disabled} onclick={() => mutate("world_fact", fact.id, fact.suppressed ? "unsuppress" : "suppress")}>{fact.suppressed ? "Unsuppress" : "Suppress"}</button>
							</div>
						</li>
					{:else}
						<li><small>No world facts</small></li>
					{/each}
				</ul>
			</section>
		</div>

		<div class="two-col">
			<section>
				<header><h2>Character Beliefs <small>{phase1.memorySnapshot.beliefs.length}</small></h2></header>
				<ul class="compact-list">
					{#each phase1.memorySnapshot.beliefs as belief (belief.id)}
						<li>
							<div>
								<code>{belief.id}</code> [{belief.ownerId}:{belief.topicKey}] = <strong>{belief.value}</strong>
								{#if belief.isPrivate}<span class="pill warn">private</span>{/if}
								<div>{belief.detail}</div>
								<small>{belief.sourceKind} · origin #{belief.originSeq} · {belief.status}</small>
							</div>
							<div class="row">
								<button type="button" {disabled} onclick={() => mutate("character_belief", belief.id, belief.pinned ? "unpin" : "pin")}>{belief.pinned ? "Unpin" : "Pin"}</button>
								<button type="button" {disabled} onclick={() => mutate("character_belief", belief.id, belief.suppressed ? "unsuppress" : "suppress")}>{belief.suppressed ? "Unsuppress" : "Suppress"}</button>
							</div>
						</li>
					{:else}
						<li><small>{phase1.groupSecretFilter ? "Suppressed by groupSecretFilter (0 leaked)" : "No beliefs"}</small></li>
					{/each}
				</ul>
			</section>

			<section>
				<header><h2>Shared Beliefs (Zero-Leak Projection) <small>{phase1.memorySnapshot.sharedBeliefs.length}</small></h2></header>
				<ul class="compact-list">
					{#each phase1.memorySnapshot.sharedBeliefs as shared (shared.topicKey)}
						<li>
							<div>
								<code>{shared.topicKey}</code> = <strong>{shared.value}</strong>
								<small>speakers: [{shared.speakerIds.join(", ")}]</small>
							</div>
						</li>
					{:else}
						<li><small>No shared beliefs projected</small></li>
					{/each}
				</ul>
			</section>
		</div>
	{:else}
		<section><small>No memory snapshot loaded yet.</small></section>
	{/if}

	{#if phase4}
		<section aria-label="Phase 4 Memory Jobs and Watermark">
			<header>
				<h2>Memory Jobs & Watermark <small>Phase 4</small></h2>
				<div class="row">
					<input aria-label="Phase 4 channel" placeholder="channel" bind:value={p4Channel} {disabled} />
					<button type="button" disabled={disabled || phase4.watermarkBusy} onclick={handleRefreshWatermark}>
						Refresh Watermark
					</button>
				</div>
			</header>
			{#if phase4.watermarkError}<p role="alert" class="error">{phase4.watermarkError}</p>{/if}
			{#if phase4.watermark}
				<div class="row" aria-label="Memory watermark summary">
					<span class="pill">channel: {phase4.watermark.channel}</span>
					<span class="pill">lastExtractedSeq: {phase4.watermark.lastExtractedSeq}</span>
					<span class="pill">lastCompressedSeq: {phase4.watermark.lastCompressedSeq}</span>
					<span class="pill" class:warn={phase4.watermark.staleCount > 0}>staleCount: {phase4.watermark.staleCount}</span>
				</div>
			{:else}
				<small>No watermark loaded yet.</small>
			{/if}

			<div class="two-col" style="margin-top: 10px;">
				<form class="stack" onsubmit={handleStartExtract}>
					<h3>Run Extraction (memory_extract_v1)</h3>
					<div class="row">
						<input aria-label="Extract startSeq" placeholder="startSeq" bind:value={p4ExtStartSeq} {disabled} />
						<input aria-label="Extract endSeq" placeholder="endSeq" bind:value={p4ExtEndSeq} {disabled} />
						<input aria-label="Phase 4 profileId" placeholder="profileId" bind:value={p4ProfileId} {disabled} />
					</div>
					<label><input type="checkbox" bind:checked={p4IncludeEpisode} {disabled} /> Include Episode summary</label>
					<button type="submit" disabled={disabled || phase4.extractBusy}>Start Extraction</button>
					{#if phase4.extractError}<p role="alert" class="error">{phase4.extractError}</p>{/if}
					{#if phase4.extractNotice}<p role="status">{phase4.extractNotice}</p>{/if}
				</form>

				<form class="stack" onsubmit={handleStartCompress}>
					<h3>Run Compression (memory_compress_v1)</h3>
					<div class="row">
						<select aria-label="Compress tier" bind:value={p4CmpTier} {disabled}>
							<option value={2}>Tier 2 (Arc)</option>
							<option value={3}>Tier 3 (Super-Arc)</option>
						</select>
						<input aria-label="Compress startSeq" placeholder="startSeq" bind:value={p4CmpStartSeq} {disabled} />
						<input aria-label="Compress endSeq" placeholder="endSeq" bind:value={p4CmpEndSeq} {disabled} />
					</div>
					<button type="submit" disabled={disabled || phase4.compressBusy}>Start Compression</button>
					{#if phase4.compressError}<p role="alert" class="error">{phase4.compressError}</p>{/if}
					{#if phase4.compressNotice}<p role="status">{phase4.compressNotice}</p>{/if}
				</form>
			</div>
		</section>

		<div class="two-col">
			<section aria-label="Character Memories Diary">
				<header>
					<h2>Character Memories / Diary <small>{phase4.characterMemories.length}</small></h2>
					<div class="row">
						<input aria-label="Diary viewer IDs" placeholder="viewerIds (csv)" bind:value={p4ViewerIdsRaw} {disabled} />
						<label><input type="checkbox" aria-label="Diary group secret filter" bind:checked={p4GroupSecretFilter} {disabled} /> Group filter</label>
						<label><input type="checkbox" aria-label="Diary include suppressed" bind:checked={p4IncludeSuppressed} {disabled} /> Suppressed</label>
						<button type="button" disabled={disabled || phase4.charMemBusy} onclick={handleLoadCharacterMemories}>List Diary</button>
					</div>
				</header>
				{#if phase4.charMemError}<p role="alert" class="error">{phase4.charMemError}</p>{/if}
				{#if phase4.charMemNotice}<p role="status">{phase4.charMemNotice}</p>{/if}
				<form class="stack" style="margin-bottom: 10px;" onsubmit={handleUpsertCharacterMemory}>
					<div class="row">
						<input aria-label="Diary ownerId" placeholder="ownerId" bind:value={cmOwnerId} {disabled} />
						<input aria-label="Diary topicKey" placeholder="topicKey" bind:value={cmTopicKey} {disabled} />
						<input aria-label="Diary originSeq" placeholder="originSeq" bind:value={cmOriginSeq} {disabled} />
					</div>
					<input aria-label="Diary summary" placeholder="summary" bind:value={cmSummary} {disabled} />
					<div class="row">
						<input aria-label="Diary emotion" placeholder="emotion" bind:value={cmEmotion} {disabled} />
						<input aria-label="Diary tension" placeholder="tension" bind:value={cmTension} {disabled} />
						<input aria-label="Diary storyDate" placeholder="YYYY-MM-DD" bind:value={cmStoryDate} {disabled} />
						<label><input type="checkbox" aria-label="Diary private" bind:checked={cmIsPrivate} {disabled} /> Private</label>
					</div>
					<button type="submit" disabled={disabled || phase4.charMemBusy}>Upsert Diary Memory</button>
				</form>
				<ul class="compact-list">
					{#each phase4.characterMemories as mem (mem.id)}
						<li>
							<div>
								<code>{mem.id}</code> [{mem.ownerId}:{mem.topicKey}] <b>{mem.status}</b>
								{#if mem.isPrivate}<span class="pill warn">private</span>{/if}
								{#if mem.userOverride}<span class="pill">override</span>{/if}
								<div>{mem.summary}</div>
								<small>{mem.storyDate} · {mem.emotion}/{mem.tension} · origin #{mem.originSeq}</small>
							</div>
						</li>
					{:else}
						<li><small>No character memories visible for current viewers</small></li>
					{/each}
				</ul>
			</section>

			<section aria-label="Memory Summaries">
				<header>
					<h2>Summaries: Episodes & Neutral Arcs</h2>
					<button type="button" disabled={disabled || phase4.summariesBusy} onclick={handleLoadSummaries}>List Summaries</button>
				</header>
				{#if phase4.summariesError}<p role="alert" class="error">{phase4.summariesError}</p>{/if}
				{#if phase4.summaries}
					<div class="stack">
						<h3>Episodes ({phase4.summaries.episodes.length})</h3>
						<ul class="compact-list">
							{#each phase4.summaries.episodes as ep (ep.id)}
								<li>
									<div>
										<code>{ep.id}</code> <strong>{ep.title}</strong> (#{ep.startSeq}-{ep.endSeq})
										<div>{ep.summary}</div>
										<small>{ep.storyDate} · witnesses [{ep.witnessIds.join(", ")}]</small>
									</div>
								</li>
							{:else}
								<li><small>No episodes visible</small></li>
							{/each}
						</ul>
						<h3>Neutral Arcs ({phase4.summaries.arcs.length})</h3>
						<ul class="compact-list">
							{#each phase4.summaries.arcs as arc (arc.id)}
								<li>
									<div>
										<code>{arc.id}</code> <strong>{arc.title}</strong> (T{arc.tier}, #{arc.startSeq}-{arc.endSeq})
										<small>{arc.startDate} → {arc.endDate}</small>
									</div>
								</li>
							{:else}
								<li><small>No arcs visible</small></li>
							{/each}
						</ul>
						<h3>Arc Blocks ({phase4.summaries.arcBlocks.length})</h3>
						<ul class="compact-list">
							{#each phase4.summaries.arcBlocks as blk (blk.id)}
								<li>
									<div>
										<code>{blk.id}</code> <strong>{blk.title}</strong> (#{blk.startSeq}-{blk.endSeq})
										<div>{blk.summary}</div>
										<small>{blk.storyDate} · witnesses [{blk.witnessIds.join(", ")}]</small>
									</div>
								</li>
							{:else}
								<li><small>No arc blocks visible</small></li>
							{/each}
						</ul>
					</div>
				{:else}
					<small>No summaries loaded yet.</small>
				{/if}
			</section>
		</div>

		<section aria-label="Memory Recall Preview">
			<header>
				<h2>Recall Preview <small>0-write</small></h2>
			</header>
			<form class="stack" onsubmit={handleRecallPreview}>
				<div class="row">
					<input aria-label="Recall speakerIds" placeholder="speakerIds (csv)" bind:value={rpSpeakerIdsRaw} {disabled} />
					<input aria-label="Recall audienceIds" placeholder="audienceIds (csv)" bind:value={rpAudienceIdsRaw} {disabled} />
					<input aria-label="Recall channel" placeholder="channel" bind:value={rpChannel} {disabled} />
					<label><input type="checkbox" aria-label="Recall group secret filter" bind:checked={rpGroupSecretFilter} {disabled} /> Group filter</label>
				</div>
				<div class="row">
					<input aria-label="Recall userMessageBody" placeholder="Virtual user message body" bind:value={rpUserMessageBody} {disabled} style="flex: 2;" />
					<input aria-label="Recall shortTermBudgetTokens" placeholder="Bucket 1 budget" bind:value={rpShortTermBudget} {disabled} style="width: 110px;" />
					<input aria-label="Recall recalledBudgetTokens" placeholder="Bucket 2 budget" bind:value={rpRecalledBudget} {disabled} style="width: 110px;" />
					<button type="submit" disabled={disabled || phase4.recallPreviewBusy}>Preview Recall</button>
				</div>
			</form>
			{#if phase4.recallPreviewError}<p role="alert" class="error">{phase4.recallPreviewError}</p>{/if}
			{#if phase4.recallPreview}
				<div class="stack" style="margin-top: 10px;">
					<div class="row">
						<span class="pill">estimatedTokens: {phase4.recallPreview.estimatedTokens}</span>
						<span class="pill">B1: {phase4.recallPreview.shortTermBudgetTokens}</span>
						<span class="pill">B2: {phase4.recallPreview.recalledBudgetTokens}</span>
						<span class="pill">used: {phase4.recallPreview.usedMemories.length}</span>
					</div>
					<pre class="preview-box" aria-label="Recall formattedBlock">{phase4.recallPreview.formattedBlock || "(empty)"}</pre>
					<ul class="compact-list">
						{#each phase4.recallPreview.usedMemories as ref (ref.position)}
							<li>
								<div>
									<code>#{ref.position}</code> [{ref.memoryKind}] <code>{ref.memoryId}</code> — {ref.label}
									<small>({ref.storyDate})</small>
								</div>
							</li>
						{/each}
					</ul>
				</div>
			{/if}
		</section>
	{/if}
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	.three-col { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; min-width: 0; }
	.stack { display: grid; gap: 6px; padding: 10px; background: #12151d; border-radius: 6px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h3 { margin: 0; font-size: 13px; color: #91c1ff; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small { font-size: 12px; color: #a4afc4; }
	.compact-list { list-style: none; padding: 8px; margin: 0; background: #12151d; border-radius: 6px; max-height: 240px; overflow: auto; display: grid; gap: 8px; }
	.compact-list li { display: grid; gap: 6px; padding-bottom: 6px; border-bottom: 1px solid #262c38; font-size: 12px; }
	.pill { margin-left: 4px; padding: 1px 6px; border-radius: 4px; background: #2a303c; font-size: 11px; }
	input:not([type="checkbox"]), select, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select { background: #191c24; min-width: 0; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled { opacity: 0.5; }
	.error { color: #ff9c9c; margin: 0; }
	.warn { color: #f6c474; }
	.preview-box { margin: 0; padding: 10px; background: #12151d; border: 1px solid #303542; border-radius: 6px; white-space: pre-wrap; font: 12px/1.5 ui-monospace, Consolas, monospace; }
	p[role="status"] { color: #91c1ff; margin: 0; }
	@media (max-width: 950px) { .two-col, .three-col { grid-template-columns: 1fr; } }
</style>
