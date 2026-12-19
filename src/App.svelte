<script lang="ts">
	import { invoke } from "@tauri-apps/api/core";
	import { onMount } from "svelte";

	interface LifecycleState {
		phase: string;
		code?: string;
		message?: string;
		reason?: string;
	}

	interface HealthSnapshot {
		lifecycleState: LifecycleState;
		pid: number;
		appVersion: string;
		buildProfile: string;
		sessionId: string | null;
		previousSessionUnclean: boolean;
		webviewVersion: string | null;
		webviewProcessFailures: number;
		frontendMountCount: number;
		lastHeartbeatMs: string;
	}

	interface DiagLogEntry {
		timeMs: string;
		level: string;
		source: string;
		message: string;
	}

	interface DiagTail {
		entries: DiagLogEntry[];
		logPath: string | null;
		panicCount: number;
	}

	let health = $state<HealthSnapshot | null>(null);
	let diag = $state<DiagTail | null>(null);
	let statusError = $state<string | null>(null);

	async function refresh() {
		try {
			health = await invoke<HealthSnapshot>("health_v1");
			diag = await invoke<DiagTail>("diag_tail_v1", { limit: 30 });
			statusError = null;
		} catch (e) {
			statusError = e instanceof Error ? e.message : String(e);
		}
	}

	onMount(() => {
		void invoke("diag_heartbeat_v1", { mounted: true }).catch(() => {});
		void refresh();

		const timer = setInterval(() => {
			void invoke("diag_heartbeat_v1", { mounted: false }).catch(() => {});
			void refresh();
		}, 2000);

		return () => clearInterval(timer);
	});
</script>

<main class="shell">
	<header>
		<h1>Sandcastle v3 — Phase 0 Instrumented Shell</h1>
		<span class="badge" data-phase={health?.lifecycleState.phase ?? "unknown"}>
			{health?.lifecycleState.phase ?? "connecting"}
		</span>
	</header>

	{#if statusError}
		<section class="panel error">
			<h2>IPC Error</h2>
			<p>{statusError}</p>
		</section>
	{/if}

	<section class="panel">
		<h2>Host & Telemetry</h2>
		{#if health}
			<dl>
				<dt>PID / Profile</dt>
				<dd>{health.pid} ({health.buildProfile}) · v{health.appVersion}</dd>
				<dt>Session ID</dt>
				<dd>{health.sessionId ?? "none"}</dd>
				<dt>Previous Unclean</dt>
				<dd>{health.previousSessionUnclean ? "YES" : "no"}</dd>
				<dt>WebView2 Runtime</dt>
				<dd>{health.webviewVersion ?? "n/a"} (failures: {health.webviewProcessFailures})</dd>
				<dt>Mount Count / Heartbeat</dt>
				<dd>{health.frontendMountCount} · {health.lastHeartbeatMs}</dd>
				{#if health.lifecycleState.code || health.lifecycleState.reason}
					<dt>Detail</dt>
					<dd>
						{health.lifecycleState.code ?? health.lifecycleState.reason}
						{health.lifecycleState.message ? ` — ${health.lifecycleState.message}` : ""}
					</dd>
				{/if}
			</dl>
		{:else}
			<p>Waiting for backend readiness…</p>
		{/if}
	</section>

	<section class="panel">
		<h2>Diagnostic Tail (Panics: {diag?.panicCount ?? 0})</h2>
		{#if diag?.logPath}
			<p class="muted">{diag.logPath}</p>
		{/if}
		<ul class="logs">
			{#each diag?.entries ?? [] as entry}
				<li>
					<span class="lvl {entry.level}">{entry.level}</span>
					<span class="src">[{entry.source}]</span>
					<span>{entry.message}</span>
				</li>
			{/each}
		</ul>
	</section>
</main>

<style>
	.shell {
		max-width: 920px;
		margin: 0 auto;
		padding: 20px;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	h1 {
		font-size: 18px;
		margin: 0;
	}
	h2 {
		font-size: 14px;
		margin: 0 0 10px 0;
		color: #9aa5ce;
	}
	.badge {
		font-size: 12px;
		font-weight: 600;
		padding: 4px 10px;
		border-radius: 999px;
		background: #24283b;
		color: #c0caf5;
		text-transform: uppercase;
	}
	.badge[data-phase="ready"] {
		background: #1e3a2f;
		color: #9ece6a;
	}
	.badge[data-phase="initializationFailed"],
	.badge[data-phase="degraded"] {
		background: #442228;
		color: #f7768e;
	}
	.panel {
		background: #1a1b26;
		border: 1px solid #292e42;
		border-radius: 8px;
		padding: 14px;
	}
	.panel.error {
		border-color: #f7768e;
	}
	dl {
		display: grid;
		grid-template-columns: 180px 1fr;
		gap: 6px 12px;
		margin: 0;
		font-size: 13px;
	}
	dt {
		color: #7aa2f7;
	}
	dd {
		margin: 0;
		word-break: break-all;
	}
	.muted {
		font-size: 12px;
		color: #565f89;
		margin: 0 0 8px 0;
	}
	.logs {
		list-style: none;
		padding: 0;
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
		font-size: 12px;
		max-height: 280px;
		overflow-y: auto;
	}
	.lvl {
		font-weight: 700;
		text-transform: uppercase;
		margin-right: 6px;
	}
	.lvl.info {
		color: #7dcfff;
	}
	.lvl.warn {
		color: #e0af68;
	}
	.lvl.error {
		color: #f7768e;
	}
	.src {
		color: #bb9af7;
		margin-right: 6px;
	}
</style>
