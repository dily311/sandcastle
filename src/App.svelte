<script lang="ts">
	import { onMount, untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { FakeBehaviorV1_Deserialize as Behavior } from "$/lib/bindings";
	import StoryTab from "$/lib/components/StoryTab.svelte";
	import MemoryTab from "$/lib/components/MemoryTab.svelte";
	import ProviderTab from "$/lib/components/ProviderTab.svelte";
	import GenerateTab from "$/lib/components/GenerateTab.svelte";
	import LibraryTab from "$/lib/components/LibraryTab.svelte";
	import SurfacesTab from "$/lib/components/SurfacesTab.svelte";
	import SyncBackupTab from "$/lib/components/SyncBackupTab.svelte";
	import NotifyTab from "$/lib/components/NotifyTab.svelte";
	import type { TaskTransport } from "$/lib/ipc/transport";
	import { createPhase1Store } from "$/lib/phase1Store.svelte";
	import { createPhase2Store } from "$/lib/phase2Store.svelte";
	import { createPhase3Store } from "$/lib/phase3Store.svelte";
	import { createPhase4Store } from "$/lib/phase4Store.svelte";
	import { createPhase5Store } from "$/lib/phase5Store.svelte";
	import { createPhase6Store } from "$/lib/phase6Store.svelte";
	import { createNotifyStore } from "$/lib/notifyStore.svelte";
	import { createTaskStore } from "$/lib/taskStore.svelte";

	type TabId = "tasks" | "story" | "memory" | "provider" | "generate" | "library" | "surfaces" | "sync" | "notify";

	let { transport, preview = false }: { transport: TaskTransport; preview?: boolean } = $props();
	const store = createTaskStore(untrack(() => transport));
	const phase1 = createPhase1Store(untrack(() => transport));
	const phase2 = createPhase2Store(untrack(() => transport));
	const phase3 = createPhase3Store(untrack(() => transport));
	const phase4 = createPhase4Store(untrack(() => transport));
	const phase5 = createPhase5Store(untrack(() => transport));
	const phase6 = createPhase6Store(untrack(() => transport));
	const notify = createNotifyStore(untrack(() => transport));
	let activeTab = $state<TabId>("tasks");
	let health = $derived(store.health);
	let phase = $derived(health?.lifecycleState);
	let phase1Disabled = $derived(phase !== undefined && phase.phase !== "ready");
	let diag = $derived(store.diag);
	let snapshot = $derived(store.snapshot);
	let requestId = $state("");
	let dispatchFirst = $state(false);
	const acknowledged = new SvelteSet<string>();

	function selectTab(tab: TabId) {
		activeTab = tab;
		if (tab === "story" && phase1.stories.length === 0) {
			void phase1.refreshStoryState();
		} else if (tab === "memory") {
			void (phase1.stories.length === 0
				? phase1.refreshStoryState().then(() => phase1.refreshMemory())
				: phase1.refreshMemory()).then(() => {
				const sid = phase1.activeStoryId || phase1.stories[0]?.id || "story-root";
				void phase4.getWatermark(sid, "scene");
				void phase4.listCharacterMemories(sid, ["person-yuna"], false, false);
				void phase4.listSummaries(sid, ["person-yuna"], false);
			});
		} else if (tab === "provider" && phase1.profiles.length === 0) {
			void phase1.refreshProviderState();
		} else if (tab === "generate") {
			void Promise.all([
				phase1.stories.length === 0 ? phase1.refreshStoryState() : Promise.resolve(),
				phase1.profiles.length === 0 ? phase1.refreshProviderState() : Promise.resolve(),
			]).then(() => {
				const sid = phase1.activeStoryId || phase1.stories[0]?.id || "story-root";
				phase2.activeStoryId = sid;
				void phase2.refreshHeldDrafts(sid);
				void phase2.refreshCacheDiagnostics(sid);
			});
		} else if (tab === "library") {
			void Promise.all([
				phase1.stories.length === 0 ? phase1.refreshStoryState() : Promise.resolve(),
				phase3.refreshLibrary(),
			]).then(() => {
				const sid = phase1.activeStoryId || phase1.stories[0]?.id || "story-root";
				void phase3.getStoryBinding(sid);
			});
		} else if (tab === "surfaces") {
			void (phase1.stories.length === 0 ? phase1.refreshStoryState() : Promise.resolve()).then(() => {
				const sid = phase1.activeStoryId || phase1.stories[0]?.id || "story-root";
				const vid = phase5.activeViewerId || "person-me";
				phase5.activeStoryId = sid;
				void phase5.listThreads(sid, vid);
				void phase5.getReadView(sid, vid);
				void phase5.listEvents(sid, phase5.includeTerminalEvents);
			});
		} else if (tab === "sync") {
			void Promise.all([
				phase6.refreshStatus(),
				phase6.listConflicts({ unresolvedOnly: phase6.conflictsUnresolvedOnly }),
			]);
		} else if (tab === "notify" && !notify.settings) {
			void notify.loadSettings();
		}
	}

	const presets = [
		"Succeed", "Stream + Checkpoints", "Fail", "Hang (Cooperative)",
		"Hang (Non-cooperative)", "Worker Panic", "Burst x8",
	] as const;
	type Preset = typeof presets[number];

	function behavior(preset: Preset): Behavior {
		const delayMs = 800;
		switch (preset) {
			case "Stream + Checkpoints":
				return {
					kind: "stream", chunks: ["chunk-1 ", "chunk-2 ", "chunk-3 ", "chunk-4"],
					chunkDelayMs: 650, dispatchBeforeChunk: dispatchFirst ? 0 : null,
				};
			case "Hang (Cooperative)":
			case "Hang (Non-cooperative)":
				return { kind: "hangUntilCancel", cooperative: preset === "Hang (Cooperative)", dispatchFirst };
			case "Fail":
				return { kind: "fail", delayMs, code: "FAKE_FAILURE", message: "Scripted failure", retryable: true, dispatchFirst };
			case "Worker Panic":
				return { kind: "panic", delayMs, message: "Scripted worker panic", dispatchFirst };
			default:
				return { kind: "succeed", delayMs, resultText: "", dispatchFirst };
		}
	}

	function launch(preset: Preset) {
		const id = requestId.trim() || crypto.randomUUID();
		const spec = { specVersion: 1, scopeKey: "harness", behavior: behavior(preset) };
		if (preset === "Burst x8") {
			for (let i = 1; i <= 8; i++) void store.submit(id + "-" + i, spec);
		} else {
			void store.submit(id, spec);
		}
	}

	onMount(() => {
		void store.start();
		void phase2.start();
		void phase4.start();
		void phase5.start();
		void phase6.start();
		const syncVisibility = () => {
			void notify.setFocus({
				visible: !document.hidden,
				storyId: phase1.activeStoryId || null,
				channel: null,
			});
		};
		syncVisibility();
		document.addEventListener("visibilitychange", syncVisibility);
		return () => {
			document.removeEventListener("visibilitychange", syncVisibility);
			store.destroy();
			phase2.destroy();
			phase4.destroy();
			phase5.destroy();
			phase6.destroy();
		};
	});
</script>

<svelte:head><title>Sandcastle v3 · Phase 0 Task Harness</title></svelte:head>

<main>
	<header>
		<h1>Sandcastle v3 <span>/</span> Diagnostic Task Harness</h1>
		<small>Phase 0 · {preview ? "Mock preview" : "Tauri"} · IPC v1</small>
	</header>

	<div class="tabs" role="tablist" aria-label="Harness tabs">
		<button role="tab" type="button" aria-selected={activeTab === "tasks"} onclick={() => selectTab("tasks")}>Tasks</button>
		<button role="tab" type="button" aria-selected={activeTab === "story"} onclick={() => selectTab("story")}>Story & CoW</button>
		<button role="tab" type="button" aria-selected={activeTab === "memory"} onclick={() => selectTab("memory")}>Memory</button>
		<button role="tab" type="button" aria-selected={activeTab === "provider"} onclick={() => selectTab("provider")}>Provider & Budget</button>
		<button role="tab" type="button" aria-selected={activeTab === "generate"} onclick={() => selectTab("generate")}>Chat (Generate)</button>
		<button role="tab" type="button" aria-selected={activeTab === "library"} onclick={() => selectTab("library")}>Library</button>
		<button role="tab" type="button" aria-selected={activeTab === "surfaces"} onclick={() => selectTab("surfaces")}>Surfaces & Schedule</button>
		<button role="tab" type="button" aria-selected={activeTab === "sync"} onclick={() => selectTab("sync")}>Sync & Backup</button>
		<button role="tab" type="button" aria-selected={activeTab === "notify"} onclick={() => selectTab("notify")}>Notifications</button>
	</div>

	{#if activeTab === "tasks"}
	<div class="top">
		<section>
			<header>
				<h2>Host & Telemetry</h2>
				<span class="badge" data-state={phase?.phase}>{phase?.phase ?? "connecting"}</span>
			</header>
			{#if phase?.phase === "initializationFailed"}
				<p class="error">{phase.code} · {phase.message}</p>
			{:else if phase?.phase === "degraded"}
				<p class="error">{phase.reason}</p>
			{/if}
			{#if health}
				<dl>
					<dt>PID / build</dt><dd>{health.pid} · {health.buildProfile} · v{health.appVersion}</dd>
					<dt>Database ID</dt><dd>{health.databaseId ?? "—"}</dd>
					<dt>Session ID</dt><dd>{health.sessionId ?? "—"}</dd>
					<dt>Previous session unclean</dt><dd class:warn={health.previousSessionUnclean}>{String(health.previousSessionUnclean)}</dd>
					<dt>SQLite / pragmas</dt><dd>{health.sqliteVersion ?? "—"} · {health.pragmasVerified ? "verified" : "unverified"}</dd>
					<dt>WebView2 / failures</dt><dd>{health.webviewVersion ?? "—"} · {health.webviewProcessFailures}</dd>
					<dt>Workers / permits / pending / leaked</dt>
					<dd class:warn={health.leakedWorkers > 0}>{health.activeWorkers} / {health.availablePermits} / {health.pendingCount} / {health.leakedWorkers}</dd>
					<dt>Mount count / heartbeat (ms)</dt><dd>{health.frontendMountCount} · {health.lastHeartbeatMs}</dd>
				</dl>
			{:else}
				<p>Waiting for host telemetry…</p>
			{/if}
		</section>

		<section>
			<header><h2>Fake Task Launcher</h2></header>
			<fieldset disabled={!store.available}>
				<div class="options">
					<input aria-label="Request ID" placeholder="Request ID (auto)" bind:value={requestId} />
					<label><input type="checkbox" bind:checked={dispatchFirst} /> Dispatch first</label>
				</div>
				<div class="presets">
					{#each presets as preset}
						<button onclick={() => launch(preset)}>{preset}</button>
					{/each}
				</div>
			</fieldset>
		</section>
	</div>

	<section>
		<header>
			<h2>Tasks & Recovery <small>{snapshot?.tasks.length ?? 0} tasks · rev {snapshot?.revision ?? "—"}</small></h2>
			<button disabled={store.syncing} onclick={() => store.resync()}>Manual Resync</button>
		</header>
		{#if store.error}<p role="alert" class="error">{store.error}</p>{/if}
		{#if store.notice && !store.error.includes(store.notice)}<p role="status">{store.notice}</p>{/if}
		<div class="scroll">
			<table>
				<thead>
					<tr><th>Task / request</th><th>Status</th><th>Progress & attempts</th><th>Actions</th></tr>
				</thead>
				<tbody>
					{#each snapshot?.tasks ?? [] as task (task.id)}
						{@const progress = store.progress.get(task.id)}
						{@const key = JSON.stringify([snapshot?.databaseId, task.id, task.version])}
						<tr>
							<td><code>{task.id}</code><small>{task.requestId}</small></td>
							<td>
								<span class="badge" data-state={task.status}>{task.status}</span> v{task.version}
								{#if task.hasUnresolvedEffect}<strong class="warn">Unresolved effect</strong>{/if}
							</td>
							<td>
								{#if progress}
									<div class="progress">{progress.current} / {progress.total ?? "?"} · {progress.cumulativeText}</div>
								{/if}
								{#if task.resultText !== null}<div>Result {JSON.stringify(task.resultText)}</div>{/if}
								{#if task.error}<div class="error">{task.error.code} · {task.error.message}</div>{/if}
								{#each task.attempts as attempt}
									<small>#{attempt.attemptNo} {attempt.status} · {attempt.dispatchState} · checkpoint {attempt.checkpointSeq}
										{#if attempt.checkpointText !== null} · {JSON.stringify(attempt.checkpointText)}{/if}
									</small>
								{:else}
									<small>Awaiting worker</small>
								{/each}
							</td>
							<td>
								{#if task.status === "pending" || task.status === "running"}
									<button disabled={!store.available} onclick={() => store.cancel(task.id, task.version)}>Cancel</button>
								{:else if task.status === "failed" || task.status === "interrupted"}
									{#if task.hasUnresolvedEffect}
										<label class="warn">
											<input type="checkbox" disabled={!store.available} checked={acknowledged.has(key)}
												onchange={e => e.currentTarget.checked ? acknowledged.add(key) : acknowledged.delete(key)} />
											Acknowledge unresolved external effect risk
										</label>
									{/if}
									<button disabled={!store.available || (task.hasUnresolvedEffect && !acknowledged.has(key))}
										onclick={() => {
											const accepted = task.hasUnresolvedEffect && acknowledged.delete(key);
											void store.resume(task.id, task.version, accepted);
										}}>Resume</button>
									<button disabled={!store.available} onclick={() => store.dismiss(task.id, task.version)}>Dismiss</button>
								{:else}
									<small>—</small>
								{/if}
							</td>
						</tr>
					{:else}
						<tr><td colspan="4">{snapshot ? "No tasks" : "No snapshot available"}</td></tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>

	<section>
		<header>
			<h2>Diagnostic Log Tail <small>Panics {diag?.panicCount ?? "—"}</small></h2>
			<button onclick={() => store.refreshHealthAndDiag()}>Refresh diagnostics</button>
		</header>
		<small>Log path · {diag?.logPath ?? "—"}</small>
		<ul>
			{#each diag?.entries ?? [] as entry}
				<li><time>{entry.timeMs}</time> <b class:error={entry.level === "error"}>{entry.level}</b> [{entry.source}] {entry.message}</li>
			{:else}
				<li>No log entries</li>
			{/each}
		</ul>
	</section>
	{:else if activeTab === "story"}
		<StoryTab {phase1} disabled={phase1Disabled} />
	{:else if activeTab === "memory"}
		<MemoryTab {phase1} {phase4} disabled={phase1Disabled} />
	{:else if activeTab === "provider"}
		<ProviderTab {phase1} {phase2} disabled={phase1Disabled} />
	{:else if activeTab === "library"}
		<LibraryTab {phase1} {phase3} disabled={phase1Disabled} />
	{:else if activeTab === "surfaces"}
		<SurfacesTab {phase1} {phase5} disabled={phase1Disabled} />
	{:else if activeTab === "sync"}
		<SyncBackupTab {phase6} disabled={phase1Disabled} />
	{:else if activeTab === "notify"}
		<NotifyTab {notify} disabled={phase1Disabled} />
	{:else}
		<GenerateTab {phase1} {phase2} {phase3} {phase4} disabled={phase1Disabled} />
	{/if}
</main>

<style>
	main {
		max-width: 1200px;
		margin: auto;
		padding: clamp(10px, 2vw, 28px);
		font-size: 13px;
		--line: #303542;
		--muted: #a4afc4;
		--blue: #91c1ff;
	}
	main, .top, .presets { display: grid; gap: 12px; min-width: 0; }
	.top { grid-template-columns: 1.1fr 1fr; }
	section {
		min-width: 0;
		padding: 16px;
		background: #191c24;
		border: 1px solid var(--line);
		border-radius: 9px;
	}
	header, label, .options { display: flex; align-items: center; gap: 8px; }
	header { justify-content: space-between; flex-wrap: wrap; }
	section header { margin-bottom: 12px; }
	h1, h2, dl, fieldset, ul { margin: 0; }
	h1 { font-size: 18px; }
	h1 span { color: #69758a; margin: 0 4px; }
	.tabs { display: flex; gap: 6px; flex-wrap: wrap; border-bottom: 1px solid var(--line); padding-bottom: 8px; }
	.tabs button[aria-selected="true"] { border-color: var(--blue); background: #1c3556; color: var(--blue); }
	h2 { font-size: 15px; }
	small, dt, time, th { font-size: 12px; color: var(--muted); font-weight: 400; }
	h2 small { margin-left: 8px; }
	dd, code, ul, .progress { font: 12px/1.55 ui-monospace, Consolas, monospace; }
	dl { display: grid; grid-template-columns: auto 1fr; gap: 5px 16px; }
	dd, input { margin: 0; min-width: 0; }
	dd, small, td, p, li { overflow-wrap: anywhere; }
	p, b, .progress { color: var(--blue); }
	.badge {
		display: inline-block;
		color: var(--muted);
		background: #2a303c;
		padding: 3px 8px;
		border-radius: 5px;
		font-weight: 600;
		font-size: 12px;
	}
	[data-state="completed"], [data-state="ready"] { color: #70e0b5; background: #183630; }
	[data-state="running"] { color: var(--blue); background: #1c3556; }
	[data-state="interrupted"], .warn { color: #f6c474; }
	[data-state="failed"], [data-state="initializationFailed"], [data-state="degraded"], .error { color: #ff9c9c; }
	fieldset { padding: 0; border: 0; min-width: 0; }
	.options { flex-wrap: wrap; gap: 12px; }
	button, input:not([type="checkbox"]) {
		background: #242a37;
		border: 1px solid #3b465a;
		border-radius: 5px;
		color: inherit;
		font: inherit;
		padding: 6px 10px;
	}
	input:not([type="checkbox"]) { flex: 1; background: #12151d; }
	input { accent-color: var(--blue); }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: var(--blue); background: #2c3a50; }
	button:disabled, input:disabled { opacity: 0.5; }
	.presets { grid-template-columns: 1fr 1fr; gap: 7px; margin-top: 12px; }
	.presets button:last-child { grid-column: span 2; color: var(--blue); }
	.scroll, ul { overflow: auto; max-height: 46vh; }
	table { border-collapse: collapse; width: 100%; text-align: left; min-width: 720px; }
	th, td { padding: 9px 10px; }
	th { position: sticky; top: 0; background: #212632; }
	td { border-bottom: 1px solid var(--line); max-width: 340px; }
	td:first-child { width: 22%; }
	td:last-child { width: 24%; }
	td small, strong { display: block; margin-top: 3px; }
	td label { margin-bottom: 7px; font-size: 12px; }
	ul { list-style: none; padding: 10px; margin-top: 10px; background: #12151d; max-height: 220px; }
	@media (max-width: 850px) {
		.top { grid-template-columns: 1fr; }
		dl { grid-template-columns: 42% 1fr; }
		section { padding: 12px; }
	}
</style>
