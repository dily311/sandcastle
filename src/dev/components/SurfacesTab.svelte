<script lang="ts">
	import type {
		EraSkinV1,
		ReadAnnotationKindV1,
		RoutineStatusV1,
		ScheduledEventKindV1,
		SurfaceKindV1,
	} from "$/lib/bindings";
	import { canonicalPairChannel, phase5Fixtures } from "$/lib/ipc/mockTransport";
	import type { Phase1Store } from "$/dev/phase1Store.svelte";
	import { parseCsvIds } from "$/dev/phase1Store.svelte";
	import type { Phase5Store } from "$/dev/phase5Store.svelte";

	let {
		phase1,
		phase5,
		disabled = false,
	}: {
		phase1: Phase1Store;
		phase5: Phase5Store;
		disabled?: boolean;
	} = $props();

	// Context bar (story + viewer switcher)
	let storyId = $state("story-root");
	let viewerId = $state("person-me");

	// Era skin form
	let eraSkin = $state<EraSkinV1>(phase5Fixtures.setEraInput.eraSkin);
	let customLabelsJson = $state(phase5Fixtures.setEraInput.customLabelsJson ?? "{}");

	// Thread upsert form
	let threadSurfaceKind = $state<SurfaceKindV1>("dm");
	let threadChannel = $state("");
	let threadTitle = $state("Yuna DM");
	let threadParticipantsRaw = $state("person-me, person-yuna");
	let threadMuted = $state(false);

	// S2 Handoff form
	let handoffFromChannel = $state("dm:person-yuna");
	let handoffSpeakersRaw = $state("person-yuna");
	let handoffAudienceRaw = $state("person-me, person-yuna");
	let handoffPlace = $state("Alley Bookstore");
	let handoffSummaryNote = $state("");
	let handoffMaxEvents = $state(6);

	// S9 ReadView annotation & progress forms
	let annEventSeq = $state("1");
	let annKind = $state<ReadAnnotationKindV1>("highlight");
	let annStartOffset = $state(0);
	let annEndOffset = $state(5);
	let annColor = $state("amber");
	let annNote = $state("Favorite line");
	let progressSeq = $state("2");
	let progressChapter = $state(0);

	// S4 Routine form
	let routinePersonId = $state("person-yuna");
	let routineChannelScope = $state("*");
	let routineWeekdayMask = $state(127);
	let routineStartMinute = $state(1380);
	let routineEndMinute = $state(1440);
	let routineStatus = $state<RoutineStatusV1>("sleep");
	let routinePlace = $state("Home");
	let routineLabel = $state("Night Sleep");

	// S12 Proactive policy & scheduler form
	let policyEnabled = $state(true);
	let quietStartMinute = $state(1380);
	let quietEndMinute = $state(420);
	let minCooldownMs = $state("1800000");
	let busyDebounceMs = $state("300000");
	let maxDailyProactive = $state(5);
	let chattinessMilli = $state(600);

	let evalChannel = $state("dm:person-yuna");
	let evalActorId = $state("person-yuna");
	let evalAudienceRaw = $state("person-me, person-yuna");
	let evalProfileId = $state("prof-fake-default");
	let evalKind = $state<ScheduledEventKindV1>("proactive_dm");
	let includeTerminal = $state(true);

	$effect(() => {
		if (phase1.activeStoryId && !phase1.stories.some(s => s.id === storyId)) {
			storyId = phase1.activeStoryId;
		}
	});

	async function refreshAllForContext() {
		await Promise.all([
			phase5.listThreads(storyId, viewerId),
			phase5.getReadView(storyId, viewerId),
			phase5.listEvents(storyId, includeTerminal),
		]);
	}

	async function handleViewerChange() {
		await Promise.all([
			phase5.listThreads(storyId, viewerId),
			phase5.getReadView(storyId, viewerId),
		]);
	}

	async function handleSetEra(e: SubmitEvent) {
		e.preventDefault();
		const saved = await phase5.setEra({
			storyId,
			eraSkin,
			customLabelsJson,
		});
		if (saved) await phase5.getReadView(storyId, viewerId);
	}

	function fillCanonicalChannel() {
		const parts = parseCsvIds(threadParticipantsRaw);
		if ((threadSurfaceKind === "dm" || threadSurfaceKind === "letter") && parts.length === 2) {
			threadChannel = canonicalPairChannel(threadSurfaceKind, parts[0], parts[1]);
		} else {
			threadChannel = `${threadSurfaceKind}:${parts[0] ?? "general"}`;
		}
	}

	async function handleUpsertThread(e: SubmitEvent) {
		e.preventDefault();
		const participants = parseCsvIds(threadParticipantsRaw);
		const channel =
			threadChannel.trim() ||
			((threadSurfaceKind === "dm" || threadSurfaceKind === "letter") && participants.length === 2
				? canonicalPairChannel(threadSurfaceKind, participants[0], participants[1])
				: `${threadSurfaceKind}:general`);
		const saved = await phase5.upsertThread({
			id: null,
			storyId,
			channel,
			surfaceKind: threadSurfaceKind,
			title: threadTitle,
			participantIds: participants,
			muted: threadMuted,
		});
		if (saved) {
			threadChannel = saved.channel;
			await phase5.listThreads(storyId, viewerId);
		}
	}

	async function runHandoff(confirm: boolean) {
		const res = await phase5.handoffToScene({
			storyId,
			fromChannel: handoffFromChannel,
			speakerIds: parseCsvIds(handoffSpeakersRaw),
			audienceIds: parseCsvIds(handoffAudienceRaw),
			targetPlace: handoffPlace || null,
			summaryNote: handoffSummaryNote || null,
			maxBridgeEvents: Number(handoffMaxEvents),
			confirm,
		});
		if (res?.confirmed) {
			await Promise.all([
				phase5.getReadView(storyId, viewerId),
				phase1.refreshStoryState(storyId),
			]);
		}
	}

	async function handleUpsertAnnotation(e: SubmitEvent) {
		e.preventDefault();
		const saved = await phase5.upsertAnnotation({
			id: null,
			storyId,
			viewerId,
			eventSeq: annEventSeq,
			kind: annKind,
			startOffset: annKind === "highlight" ? Number(annStartOffset) : null,
			endOffset: annKind === "highlight" ? Number(annEndOffset) : null,
			color: annColor,
			note: annNote,
		});
		if (saved) await phase5.getReadView(storyId, viewerId);
	}

	async function handleSetProgress(e: SubmitEvent) {
		e.preventDefault();
		const saved = await phase5.setProgress({
			storyId,
			viewerId,
			lastReadSeq: progressSeq,
			chapterIndex: Number(progressChapter),
		});
		if (saved) {
			await Promise.all([
				phase5.getReadView(storyId, viewerId),
				phase5.listThreads(storyId, viewerId),
			]);
		}
	}

	async function handleUpsertRoutine(e: SubmitEvent) {
		e.preventDefault();
		await phase5.upsertRoutine({
			id: null,
			storyId,
			personId: routinePersonId,
			channelScope: routineChannelScope || "*",
			weekdayMask: Number(routineWeekdayMask),
			startMinute: Number(routineStartMinute),
			endMinute: Number(routineEndMinute),
			status: routineStatus,
			place: routinePlace,
			label: routineLabel,
		});
	}

	async function handleSetPolicy(e: SubmitEvent) {
		e.preventDefault();
		await phase5.setProactivePolicy({
			storyId,
			enabled: policyEnabled,
			quietStartMinute: Number(quietStartMinute),
			quietEndMinute: Number(quietEndMinute),
			minCooldownMs,
			busyDebounceMs,
			maxDailyProactive: Number(maxDailyProactive),
			chattinessMilli: Number(chattinessMilli),
		});
	}

	async function handleEval(mode: "evaluate_proactive" | "busy_wake" | "poll_due") {
		await phase5.evaluateAndEnqueue({
			storyId,
			mode,
			channel: mode === "poll_due" ? null : evalChannel,
			actorId: mode === "poll_due" ? null : evalActorId,
			audienceIds: mode === "poll_due" ? [] : parseCsvIds(evalAudienceRaw),
			profileId: mode === "poll_due" ? null : evalProfileId,
			modelOverride: null,
			kind: mode === "evaluate_proactive" ? evalKind : mode === "busy_wake" ? "delayed_reply" : null,
			nowRealMs: null,
			deterministicRollMilli: null,
		});
		await phase5.listEvents(storyId, includeTerminal);
	}

	async function handleCancelEvent(eventId: string) {
		await phase5.cancelEvent(eventId);
	}
</script>

<div class="tab-grid">
	<section>
		<header>
			<h2>Surfaces & Schedule Context <small>Phase 5 · Era Skin, Threads, S2 Handoff, S9 ReadView, S4/S12 Scheduler</small></h2>
			<button type="button" {disabled} onclick={refreshAllForContext}>Refresh All</button>
		</header>
		<div class="row">
			<label class="field compact">
				Story ID
				<input aria-label="Surface story ID" bind:value={storyId} {disabled} />
			</label>
			<label class="field compact">
				Active Viewer ID
				<select aria-label="Active viewer ID" bind:value={viewerId} onchange={handleViewerChange} {disabled}>
					{#each phase1.people as person (person.id)}
						<option value={person.id}>{person.name} ({person.id})</option>
					{:else}
						<option value="person-me">Me (person-me)</option>
						<option value="person-yuna">Yuna (person-yuna)</option>
						<option value="person-minji">Minji (person-minji)</option>
					{/each}
				</select>
			</label>
			<form class="row inline-form" onsubmit={handleSetEra}>
				<label class="field compact">
					Era Skin
					<select aria-label="Era skin" bind:value={eraSkin} {disabled}>
						<option value="modern">modern</option>
						<option value="historical_letter">historical_letter</option>
						<option value="fantasy_scroll">fantasy_scroll</option>
						<option value="scifi_comm">scifi_comm</option>
					</select>
				</label>
				<label class="field">
					Custom Labels JSON
					<input aria-label="Custom labels JSON" bind:value={customLabelsJson} {disabled} />
				</label>
				<button type="submit" disabled={disabled || phase5.eraBusy}>Apply Era Skin</button>
			</form>
		</div>
		{#if phase5.eraError}<p role="alert" class="error">{phase5.eraError}</p>{/if}
		{#if phase5.eraNotice}<p role="status">{phase5.eraNotice}</p>{/if}
	</section>

	<div class="two-col">
		<section aria-label="Threads">
			<header>
				<h2>Threads <small>viewer={viewerId} · {phase5.threads.length}</small></h2>
				<button type="button" disabled={disabled || phase5.threadsBusy} onclick={() => phase5.listThreads(storyId, viewerId)}>List Threads</button>
			</header>
			{#if phase5.threadsError}<p role="alert" class="error">{phase5.threadsError}</p>{/if}
			{#if phase5.threadsNotice}<p role="status">{phase5.threadsNotice}</p>{/if}
			<ul class="compact-list">
				{#each phase5.threads as thread (thread.id)}
					<li>
						<div class="item-meta">
							<span class="badge">{thread.surfaceKind}</span>
							<strong>{thread.title}</strong>
							<code>{thread.channel}</code>
							<small>unread={thread.unreadCount} · lastRead={thread.lastReadSeq}</small>
						</div>
					</li>
				{:else}
					<li><small>No threads visible to {viewerId}.</small></li>
				{/each}
			</ul>
			<div class="divider"></div>
			<form class="stack" onsubmit={handleUpsertThread}>
				<div class="row">
					<select aria-label="Thread surface kind" bind:value={threadSurfaceKind} {disabled}>
						<option value="dm">dm</option>
						<option value="group">group</option>
						<option value="call">call</option>
						<option value="board">board</option>
						<option value="letter">letter</option>
						<option value="notice">notice</option>
					</select>
					<input aria-label="Thread title" placeholder="Title" bind:value={threadTitle} {disabled} />
					<label class="check"><input type="checkbox" bind:checked={threadMuted} {disabled} /> Muted</label>
				</div>
				<div class="row">
					<input aria-label="Thread participants" placeholder="person-me, person-yuna" bind:value={threadParticipantsRaw} {disabled} />
					<input aria-label="Thread channel" placeholder="auto-canonical if blank" bind:value={threadChannel} {disabled} />
				</div>
				<div class="row">
					<button type="button" {disabled} onclick={fillCanonicalChannel}>Fill Canonical Channel</button>
					<button type="submit" disabled={disabled || phase5.threadsBusy}>Upsert Thread</button>
				</div>
			</form>
		</section>

		<section aria-label="S2 Handoff">
			<header>
				<h2>S2 Handoff to Scene <small>0 LLM calls</small></h2>
				<div class="row">
					<button type="button" disabled={disabled || phase5.handoffBusy} onclick={() => runHandoff(false)}>Preview Handoff</button>
					<button type="button" disabled={disabled || phase5.handoffBusy} onclick={() => runHandoff(true)}>Confirm Handoff</button>
				</div>
			</header>
			{#if phase5.handoffError}<p role="alert" class="error">{phase5.handoffError}</p>{/if}
			{#if phase5.handoffNotice}<p role="status">{phase5.handoffNotice}</p>{/if}
			<div class="stack">
				<div class="row">
					<input aria-label="Handoff source channel" bind:value={handoffFromChannel} placeholder="dm:person-yuna" {disabled} />
					<input aria-label="Handoff target place" bind:value={handoffPlace} placeholder="Target place" {disabled} />
					<input aria-label="Handoff max events" class="num" type="number" min="1" max="50" bind:value={handoffMaxEvents} {disabled} />
				</div>
				<div class="row">
					<input aria-label="Handoff speaker IDs" bind:value={handoffSpeakersRaw} placeholder="speakerIds" {disabled} />
					<input aria-label="Handoff audience IDs" bind:value={handoffAudienceRaw} placeholder="audienceIds" {disabled} />
				</div>
				<input aria-label="Handoff summary note" bind:value={handoffSummaryNote} placeholder="Optional neutral summary note" {disabled} />
			</div>
			{#if phase5.handoffResult}
				<div class="preview-box" aria-label="Handoff result">
					<div><strong>{phase5.handoffResult.confirmed ? "CONFIRMED" : "PREVIEW"}</strong> · {phase5.handoffResult.handoffSummary}</div>
					<small>Eligible preview events: {phase5.handoffResult.previewEvents.length}</small>
					{#each phase5.handoffResult.previewEvents as ev (ev.uid)}
						<div><code>#{ev.seq}</code> [{ev.channel}] {ev.body}</div>
					{/each}
					{#if phase5.handoffResult.bridgeEvent}
						<div>Bridge event: <code>#{phase5.handoffResult.bridgeEvent.seq}</code> ({phase5.handoffResult.bridgeEvent.kind})</div>
					{/if}
				</div>
			{/if}
		</section>
	</div>

	<section aria-label="ReadView">
		<header>
			<h2>S9 Unified ReadView <small>viewer={viewerId} · era={phase5.readView?.eraSkin ?? eraSkin}</small></h2>
			<button type="button" disabled={disabled || phase5.readViewBusy} onclick={() => phase5.getReadView(storyId, viewerId)}>Load ReadView</button>
		</header>
		{#if phase5.readViewError}<p role="alert" class="error">{phase5.readViewError}</p>{/if}
		{#if phase5.readViewNotice}<p role="status">{phase5.readViewNotice}</p>{/if}
		{#if phase5.readView}
			<small>
				Progress: seq #{phase5.readView.progress?.lastReadSeq ?? "0"} · chapter {phase5.readView.progress?.chapterIndex ?? 0} · annotations {phase5.readView.annotations.length}
			</small>
			<div class="chapters">
				{#each phase5.readView.chapters as chapter (chapter.chapterIndex)}
					<div class="chapter">
						<strong>{chapter.title}</strong> <small>(seq #{chapter.startSeq}–#{chapter.endSeq})</small>
						<ul class="compact-list">
							{#each chapter.items as item (item.event.uid)}
								<li>
									<span class="badge">{item.renderStyle}</span>
									<code>#{item.event.seq}</code>
									<small>[{item.event.channel}]</small>
									<span>{item.event.body}</span>
								</li>
							{/each}
						</ul>
					</div>
				{:else}
					<small>No visible events for {viewerId}.</small>
				{/each}
			</div>
			{#if phase5.readView.annotations.length > 0}
				<ul class="compact-list" aria-label="Viewer annotations">
					{#each phase5.readView.annotations as ann (ann.id)}
						<li>
							<span class="badge">{ann.kind}</span>
							<code>{ann.id}</code>
							<small>seq #{ann.eventSeq} · {ann.color}</small>
							{#if ann.startOffset !== null && ann.endOffset !== null}
								<small>[{ann.startOffset}..{ann.endOffset}]</small>
							{/if}
							<span>{ann.note}</span>
						</li>
					{/each}
				</ul>
			{/if}
		{/if}
		<div class="divider"></div>
		<div class="two-col">
			<form class="stack" onsubmit={handleUpsertAnnotation}>
				<div class="row">
					<input aria-label="Annotation event seq" class="num" bind:value={annEventSeq} placeholder="seq" {disabled} />
					<select aria-label="Annotation kind" bind:value={annKind} {disabled}>
						<option value="highlight">highlight</option>
						<option value="bookmark">bookmark</option>
						<option value="note">note</option>
					</select>
					<input aria-label="Annotation start offset" class="num" type="number" min="0" bind:value={annStartOffset} {disabled} />
					<input aria-label="Annotation end offset" class="num" type="number" min="1" bind:value={annEndOffset} {disabled} />
					<input aria-label="Annotation color" class="num" bind:value={annColor} {disabled} />
				</div>
				<div class="row">
					<input aria-label="Annotation note" bind:value={annNote} placeholder="Note text" {disabled} />
					<button type="submit" disabled={disabled || phase5.readViewBusy}>Save Annotation</button>
				</div>
			</form>
			<form class="row" onsubmit={handleSetProgress}>
				<input aria-label="Read progress seq" class="num" bind:value={progressSeq} placeholder="lastReadSeq" {disabled} />
				<input aria-label="Read progress chapter" class="num" type="number" min="0" bind:value={progressChapter} {disabled} />
				<button type="submit" disabled={disabled || phase5.readViewBusy}>Mark Read Progress</button>
			</form>
		</div>
	</section>

	<div class="two-col">
		<section aria-label="S4 Routines">
			<header>
				<h2>S4 Character Routines <small>{phase5.routines.length} saved</small></h2>
			</header>
			{#if phase5.routineError}<p role="alert" class="error">{phase5.routineError}</p>{/if}
			{#if phase5.routineNotice}<p role="status">{phase5.routineNotice}</p>{/if}
			<form class="stack" onsubmit={handleUpsertRoutine}>
				<div class="row">
					<input aria-label="Routine person ID" bind:value={routinePersonId} placeholder="personId" {disabled} />
					<input aria-label="Routine channel scope" bind:value={routineChannelScope} placeholder="*" {disabled} />
					<select aria-label="Routine status" bind:value={routineStatus} {disabled}>
						<option value="free">free</option>
						<option value="busy">busy</option>
						<option value="sleep">sleep</option>
					</select>
				</div>
				<div class="row">
					<input aria-label="Routine weekday mask" class="num" type="number" min="1" max="127" bind:value={routineWeekdayMask} {disabled} />
					<input aria-label="Routine start minute" class="num" type="number" min="0" max="1439" bind:value={routineStartMinute} {disabled} />
					<input aria-label="Routine end minute" class="num" type="number" min="1" max="1440" bind:value={routineEndMinute} {disabled} />
				</div>
				<div class="row">
					<input aria-label="Routine place" bind:value={routinePlace} placeholder="Place" {disabled} />
					<input aria-label="Routine label" bind:value={routineLabel} placeholder="Label" {disabled} />
					<button type="submit" disabled={disabled || phase5.routineBusy}>Save Routine</button>
				</div>
			</form>
			<ul class="compact-list">
				{#each phase5.routines as rout (rout.id)}
					<li>
						<span class="badge">{rout.status}</span>
						<code>{rout.id}</code>
						<small>{rout.personId} · {rout.channelScope} · {rout.startMinute}–{rout.endMinute}</small>
						<span>{rout.label}</span>
					</li>
				{:else}
					<li><small>No routines saved in this session yet.</small></li>
				{/each}
			</ul>
		</section>

		<section aria-label="S12 Proactive Scheduler">
			<header>
				<h2>S12 Proactive Policy & Scheduler <small>{phase5.scheduledEvents.length} events</small></h2>
				<button type="button" disabled={disabled || phase5.scheduleBusy} onclick={() => phase5.listEvents(storyId, includeTerminal)}>Refresh Events</button>
			</header>
			{#if phase5.scheduleError}<p role="alert" class="error">{phase5.scheduleError}</p>{/if}
			{#if phase5.scheduleNotice}<p role="status">{phase5.scheduleNotice}</p>{/if}
			<form class="stack" onsubmit={handleSetPolicy}>
				<div class="row">
					<label class="check"><input type="checkbox" aria-label="Proactive enabled" bind:checked={policyEnabled} {disabled} /> Enabled</label>
					<input aria-label="Quiet start minute" class="num" type="number" min="0" max="1439" bind:value={quietStartMinute} {disabled} />
					<input aria-label="Quiet end minute" class="num" type="number" min="0" max="1439" bind:value={quietEndMinute} {disabled} />
					<input aria-label="Max daily proactive" class="num" type="number" min="0" bind:value={maxDailyProactive} {disabled} />
				</div>
				<div class="row">
					<input aria-label="Min cooldown ms" bind:value={minCooldownMs} placeholder="minCooldownMs" {disabled} />
					<input aria-label="Busy debounce ms" bind:value={busyDebounceMs} placeholder="busyDebounceMs" {disabled} />
					<input aria-label="Chattiness milli" class="num" type="number" min="0" max="1000" bind:value={chattinessMilli} {disabled} />
					<button type="submit" disabled={disabled || phase5.scheduleBusy}>Save Policy</button>
				</div>
			</form>
			<div class="divider"></div>
			<div class="stack">
				<div class="row">
					<input aria-label="Eval channel" bind:value={evalChannel} placeholder="dm:person-yuna" {disabled} />
					<input aria-label="Eval actor ID" bind:value={evalActorId} placeholder="person-yuna" {disabled} />
					<input aria-label="Eval profile ID" bind:value={evalProfileId} placeholder="prof-fake-default" {disabled} />
				</div>
				<div class="row">
					<input aria-label="Eval audience IDs" bind:value={evalAudienceRaw} placeholder="person-me, person-yuna" {disabled} />
					<select aria-label="Eval event kind" bind:value={evalKind} {disabled}>
						<option value="proactive_dm">proactive_dm</option>
						<option value="incoming_call">incoming_call</option>
						<option value="delayed_reply">delayed_reply</option>
						<option value="letter_delivery">letter_delivery</option>
					</select>
				</div>
				<div class="row">
					<button type="button" disabled={disabled || phase5.scheduleBusy} onclick={() => handleEval("evaluate_proactive")}>Evaluate Proactive</button>
					<button type="button" disabled={disabled || phase5.scheduleBusy} onclick={() => handleEval("busy_wake")}>Trigger Busy-Wake</button>
					<button type="button" disabled={disabled || phase5.scheduleBusy} onclick={() => handleEval("poll_due")}>Poll Due (Tick)</button>
					<label class="check"><input type="checkbox" bind:checked={includeTerminal} onchange={() => phase5.listEvents(storyId, includeTerminal)} {disabled} /> Include terminal</label>
				</div>
			</div>
			<ul class="compact-list">
				{#each phase5.scheduledEvents as ev (ev.id)}
					<li>
						<div class="item-meta">
							<span class="badge" data-state={ev.status}>{ev.status}</span>
							<code>{ev.id}</code>
							<small>{ev.kind} · {ev.channel} · nudges={ev.nudgeCount}</small>
							{#if ev.deliveredEventSeq}<small>seq #{ev.deliveredEventSeq}</small>{/if}
						</div>
						{#if ev.status === "pending" || ev.status === "dispatched"}
							<button type="button" disabled={disabled || phase5.scheduleBusy} onclick={() => handleCancelEvent(ev.id)}>Cancel</button>
						{/if}
					</li>
				{:else}
					<li><small>No scheduled events.</small></li>
				{/each}
			</ul>
		</section>
	</div>
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	.stack, .chapters { display: grid; gap: 8px; margin-bottom: 10px; }
	.chapter { display: grid; gap: 4px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	.inline-form { flex: 1; min-width: 300px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small { font-size: 12px; color: #a4afc4; }
	.field { display: grid; gap: 3px; flex: 1; min-width: 140px; font-size: 12px; color: #a4afc4; }
	.field.compact { flex: 0 1 160px; min-width: 120px; }
	.num { width: 76px; flex: 0 0 76px; }
	.check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: #a4afc4; }
	input:not([type="checkbox"]), select, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select { background: #12151d; min-width: 0; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled { opacity: 0.5; }
	.compact-list { list-style: none; padding: 8px; margin: 6px 0 0; background: #12151d; border-radius: 6px; display: grid; gap: 7px; max-height: 240px; overflow: auto; }
	.compact-list li { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 12px; flex-wrap: wrap; }
	.item-meta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; flex: 1; min-width: 180px; }
	.badge { display: inline-block; padding: 2px 7px; border-radius: 5px; background: #2a303c; color: #a4afc4; font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
	.badge[data-state="delivered"] { color: #70e0b5; background: #183630; }
	.badge[data-state="cancelled"], .badge[data-state="failed"] { color: #ff9c9c; background: #3b2024; }
	.divider { border-top: 1px solid #303542; margin: 10px 0; }
	.preview-box { margin: 8px 0 0; padding: 8px; background: #12151d; border: 1px solid #303542; border-radius: 6px; font: 12px/1.5 ui-monospace, Consolas, monospace; display: grid; gap: 4px; }
	.error { color: #ff9c9c; margin: 4px 0; }
	p[role="status"] { color: #91c1ff; margin: 4px 0; }
	@media (max-width: 900px) { .two-col { grid-template-columns: 1fr; } }
</style>
