<script lang="ts">
	import type { ClockDriverV1, PersonKindV1 } from "$/lib/bindings";
	import { parseCsvIds, type Phase1Store } from "$/lib/phase1Store.svelte";

	let { phase1, disabled = false }: { phase1: Phase1Store; disabled?: boolean } = $props();

	// Person creation form
	let personId = $state("");
	let personKind = $state<PersonKindV1>("character");
	let personName = $state("");

	// Story creation form
	let storyTitle = $state("");
	let storyPersonaId = $state("person-me");
	let storyDriver = $state<ClockDriverV1>("manual");

	// Event append form
	let eventChannel = $state("scene");
	let eventKind = $state("message");
	let eventActorId = $state("person-me");
	let eventBody = $state("");
	let eventAudience = $state("person-me, person-yuna");

	// Fork form
	let forkSeq = $state("1");
	let forkTitle = $state("");

	// Clock form
	let clockDriver = $state<ClockDriverV1>("manual");
	let clockAtMs = $state("1766210400000");
	let clockPaused = $state(false);
	let clockCapHours = $state("");

	// Event mutate form
	let editBodyBySeq = $state<Record<string, string>>({});

	let activeStory = $derived(phase1.stories.find(s => s.id === phase1.activeStoryId) ?? phase1.timeline?.story ?? null);

	async function handleCreatePerson(e: SubmitEvent) {
		e.preventDefault();
		if (!personName.trim()) return;
		const created = await phase1.createPerson({
			id: personId,
			kind: personKind,
			name: personName,
		});
		if (created) {
			personId = "";
			personName = "";
		}
	}

	async function handleCreateStory(e: SubmitEvent) {
		e.preventDefault();
		if (!storyTitle.trim()) return;
		const created = await phase1.createStory({
			title: storyTitle,
			personaId: storyPersonaId,
			clockDriver: storyDriver,
			initialClockAtMs: Date.now().toString(),
		});
		if (created) storyTitle = "";
	}

	async function handleAppendEvent(e: SubmitEvent) {
		e.preventDefault();
		if (!phase1.activeStoryId || !eventBody.trim()) return;
		const created = await phase1.appendEvent({
			storyId: phase1.activeStoryId,
			channel: eventChannel,
			kind: eventKind,
			actorId: eventActorId,
			body: eventBody,
			audienceIds: parseCsvIds(eventAudience),
		});
		if (created) eventBody = "";
	}

	async function handleFork(e: SubmitEvent) {
		e.preventDefault();
		if (!phase1.activeStoryId || !forkTitle.trim()) return;
		const forked = await phase1.forkStory({
			parentStoryId: phase1.activeStoryId,
			forkSeq,
			title: forkTitle,
		});
		if (forked) forkTitle = "";
	}

	async function handleSetClock(e: SubmitEvent) {
		e.preventDefault();
		if (!phase1.activeStoryId) return;
		const cap = clockCapHours.trim();
		await phase1.setClock({
			storyId: phase1.activeStoryId,
			driver: clockDriver,
			clockAtMs,
			paused: clockPaused,
			storyCapHours: cap === "" ? null : Number(cap),
			clearStoryCap: cap === "",
		});
	}
</script>

<div class="tab-grid">
	{#if phase1.storyError}<p role="alert" class="error">{phase1.storyError}</p>{/if}
	{#if phase1.storyNotice}<p role="status">{phase1.storyNotice}</p>{/if}

	<div class="two-col">
		<section>
			<header>
				<h2>People <small>{phase1.people.length}</small></h2>
				<div class="row">
					<label><input type="checkbox" bind:checked={phase1.includeDeleted} onchange={() => phase1.refreshStoryState()} /> Include deleted</label>
					<button type="button" onclick={() => phase1.refreshStoryState()}>Refresh</button>
				</div>
			</header>
			<form class="form-row" onsubmit={handleCreatePerson}>
				<input aria-label="Person ID" placeholder="ID (auto)" bind:value={personId} {disabled} />
				<select aria-label="Person kind" bind:value={personKind} {disabled}>
					<option value="character">character</option>
					<option value="cast">cast</option>
					<option value="persona">persona</option>
				</select>
				<input aria-label="Person name" placeholder="Name" bind:value={personName} {disabled} />
				<button type="submit" {disabled}>Add Person</button>
			</form>
			<ul class="compact-list">
				{#each phase1.people as person (person.id)}
					<li>
						<span><code>{person.id}</code> · {person.name} <small>({person.kind})</small>{#if person.deletedAtMs} <b class="warn">deleted</b>{/if}</span>
						{#if !person.deletedAtMs}
							<button type="button" {disabled} onclick={() => phase1.softDelete("person", person.id)}>Soft Delete</button>
						{/if}
					</li>
				{:else}
					<li><small>No people loaded</small></li>
				{/each}
			</ul>
		</section>

		<section>
			<header>
				<h2>Stories & CoW Branches <small>{phase1.stories.length}</small></h2>
				<select aria-label="Active story" bind:value={phase1.activeStoryId} onchange={() => phase1.refreshTimeline(phase1.activeStoryId)}>
					{#each phase1.stories as story (story.id)}
						<option value={story.id}>{story.title} ({story.id})</option>
					{/each}
				</select>
			</header>
			<form class="form-row" onsubmit={handleCreateStory}>
				<input aria-label="Story title" placeholder="New story title" bind:value={storyTitle} {disabled} />
				<input aria-label="Story persona ID" placeholder="Persona ID" bind:value={storyPersonaId} {disabled} />
				<select aria-label="Story clock driver" bind:value={storyDriver} {disabled}>
					<option value="manual">manual</option>
					<option value="narrative">narrative</option>
					<option value="realtime">realtime</option>
				</select>
				<button type="submit" {disabled}>Create Story</button>
			</form>
			<ul class="compact-list">
				{#each phase1.stories as story (story.id)}
					<li>
						<span>
							<code>{story.id}</code> · {story.title}
							{#if story.parentId}<small>fork of {story.parentId}@{story.forkSeq} (rev {story.forkRevision})</small>{/if}
							<small>epoch {story.cacheEpoch} · {story.clock.driver}</small>
							{#if story.deletedAtMs}<b class="warn">deleted</b>{/if}
						</span>
						{#if !story.deletedAtMs}
							<button type="button" {disabled} onclick={() => phase1.softDelete("story", story.id)}>Soft Delete</button>
						{/if}
					</li>
				{/each}
			</ul>
		</section>
	</div>

	<div class="two-col">
		<section>
			<header><h2>Fork Active Story</h2></header>
			<form class="form-row" onsubmit={handleFork}>
				<input aria-label="Fork sequence" placeholder="forkSeq" bind:value={forkSeq} {disabled} />
				<input aria-label="Fork title" placeholder="Branch title" bind:value={forkTitle} {disabled} />
				<button type="submit" disabled={disabled || !phase1.activeStoryId}>Fork</button>
			</form>
			{#if activeStory}
				<small>Selected: <code>{activeStory.id}</code> · clock {activeStory.clock.effectiveClockAtMs} (capExceeded={String(activeStory.clock.capExceeded)})</small>
			{/if}
		</section>

		<section>
			<header><h2>Story Clock</h2></header>
			<form class="form-row" onsubmit={handleSetClock}>
				<select aria-label="Clock driver" bind:value={clockDriver} {disabled}>
					<option value="manual">manual</option>
					<option value="narrative">narrative</option>
					<option value="realtime">realtime</option>
				</select>
				<input aria-label="Clock epoch ms" placeholder="clockAtMs" bind:value={clockAtMs} {disabled} />
				<input aria-label="Clock cap hours" placeholder="cap hrs (empty=clear)" bind:value={clockCapHours} {disabled} />
				<label><input type="checkbox" bind:checked={clockPaused} {disabled} /> Paused</label>
				<button type="submit" disabled={disabled || !phase1.activeStoryId}>Set Clock</button>
			</form>
		</section>
	</div>

	<section>
		<header>
			<h2>Timeline & Events <small>rev {phase1.timeline?.revision ?? "—"} · {phase1.timeline?.events.length ?? 0} events</small></h2>
			<div class="row">
				<input aria-label="Timeline channel filter" placeholder="channel filter" bind:value={phase1.timelineChannel} />
				<input aria-label="Timeline viewer filter" placeholder="viewerIds (csv)" bind:value={phase1.timelineViewerFilter} />
				<button type="button" onclick={() => phase1.refreshTimeline()}>Filter</button>
			</div>
		</header>
		<form class="form-row" onsubmit={handleAppendEvent}>
			<input aria-label="Event channel" placeholder="scene / dm:id" bind:value={eventChannel} {disabled} />
			<input aria-label="Event kind" placeholder="message" bind:value={eventKind} {disabled} />
			<input aria-label="Event actor ID" placeholder="actorId" bind:value={eventActorId} {disabled} />
			<input aria-label="Event audience IDs" placeholder="audienceIds (csv)" bind:value={eventAudience} {disabled} />
			<input aria-label="Event body" placeholder="Event body" bind:value={eventBody} {disabled} />
			<button type="submit" disabled={disabled || !phase1.activeStoryId}>Append Event</button>
		</form>

		<div class="scroll">
			<table>
				<thead>
					<tr><th>Seq / Owner</th><th>Channel / Audience</th><th>Body</th><th>Mutate</th></tr>
				</thead>
				<tbody>
					{#each phase1.timeline?.events ?? [] as ev (ev.seq + ":" + ev.ownerStoryId)}
						<tr>
							<td>
								<code>#{ev.seq}</code> <small>v{ev.rev}</small>
								<small>owner: {ev.ownerStoryId}</small>
							</td>
							<td>
								<code>{ev.channel}</code>
								<small>{ev.actorName ?? ev.actorId ?? "—"} → [{ev.audienceIds.join(", ")}]</small>
							</td>
							<td>{ev.body}</td>
							<td>
								<div class="row">
									<input
										aria-label="Edit event #{ev.seq}"
										placeholder="New body"
										value={editBodyBySeq[ev.seq] ?? ""}
										oninput={e => { editBodyBySeq[ev.seq] = e.currentTarget.value; }}
										{disabled}
									/>
									<button type="button" {disabled} onclick={() => phase1.mutateEvent({
										storyId: phase1.activeStoryId,
										seq: ev.seq,
										mutation: { op: "editBody", body: editBodyBySeq[ev.seq] ?? ev.body },
									})}>Edit</button>
									<button type="button" {disabled} onclick={() => phase1.mutateEvent({
										storyId: phase1.activeStoryId,
										seq: ev.seq,
										mutation: { op: "softDelete" },
									})}>Delete</button>
									<button type="button" {disabled} onclick={() => phase1.mutateEvent({
										storyId: phase1.activeStoryId,
										seq: ev.seq,
										mutation: { op: "purge" },
									})}>Purge</button>
								</div>
							</td>
						</tr>
					{:else}
						<tr><td colspan="4"><small>No events on timeline</small></td></tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>

	<section>
		<header>
			<h2>FTS Search <small>{phase1.searchResults.length} hits</small></h2>
			<div class="row">
				<input aria-label="Story search query" placeholder="Search body text..." bind:value={phase1.searchQuery} />
				<button type="button" onclick={() => phase1.searchEvents()}>Search</button>
			</div>
		</header>
		<ul class="compact-list">
			{#each phase1.searchResults as hit (hit.uid)}
				<li><code>#{hit.seq}</code> [{hit.channel}] {hit.body}</li>
			{:else}
				<li><small>No search hits</small></li>
			{/each}
		</ul>
	</section>
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row, .form-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small { font-size: 12px; color: #a4afc4; }
	.form-row { margin-bottom: 10px; }
	.compact-list { list-style: none; padding: 8px; margin: 0; background: #12151d; border-radius: 6px; max-height: 180px; overflow: auto; display: grid; gap: 6px; }
	.compact-list li { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 12px; }
	.scroll { overflow: auto; max-height: 36vh; }
	table { border-collapse: collapse; width: 100%; text-align: left; }
	th, td { padding: 8px; border-bottom: 1px solid #303542; font-size: 12px; }
	th { background: #212632; color: #a4afc4; font-weight: 400; }
	input:not([type="checkbox"]), select, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select { background: #12151d; min-width: 0; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled { opacity: 0.5; }
	.error { color: #ff9c9c; margin: 0; }
	.warn { color: #f6c474; }
	p[role="status"] { color: #91c1ff; margin: 0; }
	@media (max-width: 850px) { .two-col { grid-template-columns: 1fr; } }
</style>
