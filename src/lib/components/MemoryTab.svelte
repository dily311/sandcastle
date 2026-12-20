<script lang="ts">
	import type { BeliefSourceKindV1, MemoryItemKindV1, ShortTermKindV1, WorldFactKindV1 } from "$/lib/bindings";
	import { parseCsvIds, type Phase1Store } from "$/lib/phase1Store.svelte";

	let { phase1, disabled = false }: { phase1: Phase1Store; disabled?: boolean } = $props();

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
	p[role="status"] { color: #91c1ff; margin: 0; }
	@media (max-width: 950px) { .two-col, .three-col { grid-template-columns: 1fr; } }
</style>
