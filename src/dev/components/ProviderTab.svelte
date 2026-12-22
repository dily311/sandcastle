<script lang="ts">
	import type { ProviderKindV1 } from "$/lib/bindings";
	import type { Phase1Store } from "$/dev/phase1Store.svelte";
	import type { Phase2Store } from "$/dev/phase2Store.svelte";

	let { phase1, phase2, disabled = false }: { phase1: Phase1Store; phase2?: Phase2Store; disabled?: boolean } = $props();

	// Profile form
	let profileId = $state("");
	let profileName = $state("");
	let profileKind = $state<ProviderKindV1>("openai");
	let profileBaseUrl = $state("");
	let profileModel = $state("gpt-4o-mini");
	let profileMaxContext = $state(32768);
	let profileMaxOutput = $state(4096);
	let profileEnabled = $state(true);

	// Secret form (ephemeral input cleared immediately after submit)
	let secretProfileId = $state("prof-fake-default");
	let secretValue = $state("");

	// Budget policy form
	let autoPaidEnabled = $state(false);
	let dailyLimitMicrousd = $state("5000000");
	let monthlyLimitMicrousd = $state("20000000");

	// Context planner form
	let maxContextTokens = $state(32768);
	let maxOutputTokens = $state(4096);
	let staticSystemTokens = $state(800);
	let currentUserInputTokens = $state(400);
	let pinnedMemoryTokens = $state(500);
	let activeShortTermTokens = $state(500);
	let recentKTokens = $state(1000);

	function fillVertexPreset() {
		profileId = "prof-vertex-38flash";
		profileName = "Vertex AI Gemini 3.8 Flash";
		profileKind = "vertex";
		profileBaseUrl = "global";
		profileModel = "gemini-3.8-flash";
		profileMaxContext = 1048576;
		profileMaxOutput = 8192;
		profileEnabled = true;
	}

	function fillGoogleAiStudioPreset() {
		profileId = "prof-gemini-3flash";
		profileName = "Google AI Studio Gemini 3 Flash";
		profileKind = "gemini";
		profileBaseUrl = "";
		profileModel = "gemini-3-flash-preview";
		profileMaxContext = 1048576;
		profileMaxOutput = 8192;
		profileEnabled = true;
	}

	function fillOpenRouterFreePreset() {
		profileId = "prof-openrouter-free";
		profileName = "OpenRouter Free (Flint)";
		profileKind = "openai";
		profileBaseUrl = "https://openrouter.ai/api/v1";
		profileModel = "~recursive/flint-latest:free";
		profileMaxContext = 131072;
		profileMaxOutput = 4096;
		profileEnabled = true;
	}

	function fillNvidiaNimPreset() {
		profileId = "prof-nvidia-nim";
		profileName = "NVIDIA NIM Qwen 4";
		profileKind = "openai";
		profileBaseUrl = "https://integrate.api.nvidia.com/v1";
		profileModel = "qwen/qwen4-35b-a3b";
		profileMaxContext = 131072;
		profileMaxOutput = 4096;
		profileEnabled = true;
	}

	function fillClaudePreset() {
		profileId = "prof-claude-sonnet45";
		profileName = "Claude Sonnet 4.5";
		profileKind = "claude";
		profileBaseUrl = "";
		profileModel = "claude-sonnet-4-5";
		profileMaxContext = 200000;
		profileMaxOutput = 8192;
		profileEnabled = true;
	}

	async function handleListModels(targetProfileId: string) {
		if (!phase2) return;
		await phase2.listModels(targetProfileId);
	}

	async function handleUpsertProfile(e: SubmitEvent) {
		e.preventDefault();
		if (!profileName.trim() || !profileModel.trim()) return;
		const saved = await phase1.upsertProfile({
			id: profileId,
			name: profileName,
			providerKind: profileKind,
			baseUrl: profileBaseUrl,
			defaultModel: profileModel,
			maxContextTokens: Number(profileMaxContext),
			maxOutputTokens: Number(profileMaxOutput),
			enabled: profileEnabled,
		});
		if (saved) {
			secretProfileId = saved.id;
			profileId = "";
			profileName = "";
		}
	}

	async function handleSetSecret(clear: boolean) {
		if (!secretProfileId.trim()) return;
		const pending = clear ? null : secretValue;
		secretValue = ""; // Clear immediately before awaiting IPC.
		await phase1.setSecret(secretProfileId, pending);
	}

	async function handleSetBudget(e: SubmitEvent) {
		e.preventDefault();
		await phase1.setBudgetPolicy({
			autoPaidEnabled,
			dailyLimitMicrousd,
			monthlyLimitMicrousd,
		});
	}

	async function handlePlanContext(e: SubmitEvent) {
		e.preventDefault();
		await phase1.planContext({
			maxContextTokens: Number(maxContextTokens),
			maxOutputTokens: Number(maxOutputTokens),
			staticSystemTokens: Number(staticSystemTokens),
			currentUserInputTokens: Number(currentUserInputTokens),
			pinnedMemoryTokens: Number(pinnedMemoryTokens),
			activeShortTermTokens: Number(activeShortTermTokens),
			recentKTokens: Number(recentKTokens),
		});
	}
</script>

<div class="tab-grid">
	{#if phase1.providerError}<p role="alert" class="error">{phase1.providerError}</p>{/if}
	{#if phase1.providerNotice}<p role="status">{phase1.providerNotice}</p>{/if}

	<div class="two-col">
		<section>
			<header>
				<h2>Provider Profiles <small>{phase1.profiles.length}</small></h2>
				<div class="row">
					<button type="button" {disabled} onclick={fillVertexPreset}>Fill Vertex gemini-3.8-flash Preset</button>
					<button type="button" {disabled} onclick={fillGoogleAiStudioPreset}>Google AI Studio</button>
					<button type="button" {disabled} onclick={fillOpenRouterFreePreset}>OpenRouter Free</button>
					<button type="button" {disabled} onclick={fillNvidiaNimPreset}>NVIDIA NIM</button>
					<button type="button" {disabled} onclick={fillClaudePreset}>Claude</button>
					<button type="button" onclick={() => phase1.refreshProviderState()}>Refresh</button>
				</div>
			</header>
			<form class="stack" onsubmit={handleUpsertProfile}>
				<div class="row">
					<input aria-label="Profile ID" placeholder="ID (auto)" bind:value={profileId} {disabled} />
					<input aria-label="Profile name" placeholder="Name" bind:value={profileName} {disabled} />
					<select aria-label="Provider kind" bind:value={profileKind} {disabled}>
						<option value="openai">openai</option>
						<option value="claude">claude</option>
						<option value="gemini">gemini</option>
						<option value="vertex">vertex</option>
						<option value="novelai">novelai</option>
						<option value="fake">fake</option>
					</select>
				</div>
				<div class="row">
					<input aria-label="Profile base URL" placeholder='baseUrl ("" = default)' bind:value={profileBaseUrl} {disabled} />
					<input aria-label="Profile default model" placeholder="defaultModel" bind:value={profileModel} {disabled} />
				</div>
				<div class="row">
					<input type="number" aria-label="Profile maxContextTokens" bind:value={profileMaxContext} {disabled} />
					<input type="number" aria-label="Profile maxOutputTokens" bind:value={profileMaxOutput} {disabled} />
					<label><input type="checkbox" bind:checked={profileEnabled} {disabled} /> Enabled</label>
					<button type="submit" {disabled}>Save Profile</button>
				</div>
			</form>
			<ul class="compact-list">
				{#each phase1.profiles as profile (profile.id)}
					<li>
						<span>
							<code>{profile.id}</code> · {profile.name} ({profile.providerKind})
							<small>model={profile.defaultModel} · baseUrl={JSON.stringify(profile.baseUrl)}</small>
						</span>
						<span class="row">
							{#if phase2}
								<button type="button" disabled={disabled || phase2.modelsBusy} onclick={() => handleListModels(profile.id)}>List Models</button>
							{/if}
							<span class="badge" data-has-secret={profile.hasSecret}>
								hasSecret={String(profile.hasSecret)}
							</span>
						</span>
					</li>
				{:else}
					<li><small>No profiles loaded</small></li>
				{/each}
			</ul>
			{#if phase2}
				{#if phase2.modelsError}
					<p role="alert" class="error">{phase2.modelsError}</p>
				{:else if phase2.models.length > 0}
					<small>Models for <code>{phase2.modelsProfileId}</code>: {phase2.models.join(", ")}</small>
				{/if}
			{/if}
		</section>

		<div class="stack-outer">
			<section>
				<header><h2>Secret Store Boundary (Zero Echo)</h2></header>
				<div class="row">
					<select aria-label="Secret profile ID" bind:value={secretProfileId} {disabled}>
						{#each phase1.profiles as profile (profile.id)}
							<option value={profile.id}>{profile.id}</option>
						{/each}
					</select>
					<input type="password" aria-label="Secret value" placeholder="API key (never echoed)" bind:value={secretValue} {disabled} />
					<button type="button" disabled={disabled || !secretValue.trim()} onclick={() => handleSetSecret(false)}>Set Secret</button>
					<button type="button" {disabled} onclick={() => handleSetSecret(true)}>Clear Secret</button>
				</div>
				{#if phase1.lastSecretStatus}
					<small>Last status: <code>{phase1.lastSecretStatus.profileId}</code> → hasSecret={String(phase1.lastSecretStatus.hasSecret)}</small>
				{/if}
			</section>

			<section>
				<header><h2>Budget Policy & Ledger</h2></header>
				{#if phase1.budget}
					<small>
						spent daily={phase1.budget.dailySpentMicrousd}µ$ · monthly={phase1.budget.monthlySpentMicrousd}µ$ ·
						reserved={phase1.budget.reservedMicrousd}µ$ · unresolved={phase1.budget.unresolvedCount}
					</small>
				{/if}
				<form class="row" onsubmit={handleSetBudget}>
					<label><input type="checkbox" bind:checked={autoPaidEnabled} {disabled} /> autoPaidEnabled</label>
					<input aria-label="Daily limit microusd" placeholder="dailyLimitMicrousd" bind:value={dailyLimitMicrousd} {disabled} />
					<input aria-label="Monthly limit microusd" placeholder="monthlyLimitMicrousd" bind:value={monthlyLimitMicrousd} {disabled} />
					<button type="submit" {disabled}>Update Policy</button>
				</form>
			</section>
		</div>
	</div>

	<section>
		<header><h2>4-Bucket Context Planner (S7-C)</h2></header>
		<form class="planner-grid" onsubmit={handlePlanContext}>
			<label>maxContextTokens <input type="number" aria-label="maxContextTokens" bind:value={maxContextTokens} {disabled} /></label>
			<label>maxOutputTokens <input type="number" aria-label="maxOutputTokens" bind:value={maxOutputTokens} {disabled} /></label>
			<label>staticSystemTokens <input type="number" aria-label="staticSystemTokens" bind:value={staticSystemTokens} {disabled} /></label>
			<label>currentUserInputTokens <input type="number" aria-label="currentUserInputTokens" bind:value={currentUserInputTokens} {disabled} /></label>
			<label>pinnedMemoryTokens <input type="number" aria-label="pinnedMemoryTokens" bind:value={pinnedMemoryTokens} {disabled} /></label>
			<label>activeShortTermTokens <input type="number" aria-label="activeShortTermTokens" bind:value={activeShortTermTokens} {disabled} /></label>
			<label>recentKTokens <input type="number" aria-label="recentKTokens" bind:value={recentKTokens} {disabled} /></label>
			<button type="submit" {disabled}>Plan Context</button>
		</form>

		{#if phase1.contextPlanError}
			<p role="alert" class="error">{phase1.contextPlanError}</p>
		{/if}
		{#if phase1.contextPlan}
			<dl class="plan-metrics">
				<dt>availableTokens</dt><dd>{phase1.contextPlan.availableTokens}</dd>
				<dt>mandatoryTokens</dt><dd>{phase1.contextPlan.mandatoryTokens}</dd>
				<dt>bucket1UsedTokens</dt><dd>{phase1.contextPlan.bucket1UsedTokens}</dd>
				<dt>bucket2DynamicBudget</dt><dd>{phase1.contextPlan.bucket2DynamicBudget}</dd>
				<dt>bucket3Zone1SummaryBudget</dt><dd>{phase1.contextPlan.bucket3Zone1SummaryBudget}</dd>
				<dt>bucket4Zone1HistoryBudget</dt><dd>{phase1.contextPlan.bucket4Zone1HistoryBudget}</dd>
				<dt>totalAllocatedTokens</dt><dd>{phase1.contextPlan.totalAllocatedTokens}</dd>
			</dl>
		{/if}
	</section>
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	.stack, .stack-outer { display: grid; gap: 10px; }
	.stack { margin-bottom: 10px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small, dt { font-size: 12px; color: #a4afc4; }
	.compact-list { list-style: none; padding: 8px; margin: 0; background: #12151d; border-radius: 6px; display: grid; gap: 6px; }
	.compact-list li { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 12px; }
	.badge { padding: 2px 7px; border-radius: 5px; background: #2a303c; color: #a4afc4; font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
	.badge[data-has-secret="true"] { color: #70e0b5; background: #183630; }
	.planner-grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; align-items: end; margin-bottom: 10px; }
	.planner-grid label { display: grid; gap: 3px; font-size: 12px; color: #a4afc4; }
	.plan-metrics { display: grid; grid-template-columns: auto 1fr; gap: 4px 16px; margin: 0; font: 12px/1.5 ui-monospace, Consolas, monospace; }
	input:not([type="checkbox"]), select, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select { background: #12151d; min-width: 0; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled { opacity: 0.5; }
	.error { color: #ff9c9c; margin: 6px 0 0; }
	p[role="status"] { color: #91c1ff; margin: 0; }
	@media (max-width: 900px) { .two-col, .planner-grid { grid-template-columns: 1fr; } }
</style>
