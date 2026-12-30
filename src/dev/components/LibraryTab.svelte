<script lang="ts">
	import type { LibraryItemV1_Serialize as LibraryItem, LibraryKindV1, LibraryScopeV1 } from "$/lib/bindings";
	import { phase3Fixtures } from "$/lib/ipc/mockTransport";
	import type { Phase1Store } from "$/dev/phase1Store.svelte";
	import { parseCsvIds } from "$/dev/phase1Store.svelte";
	import type { Phase3Store } from "$/dev/phase3Store.svelte";

	let {
		phase1,
		phase3,
		disabled = false,
	}: {
		phase1: Phase1Store;
		phase3: Phase3Store;
		disabled?: boolean;
	} = $props();

	// Tavern import form
	let importScope = $state<LibraryScopeV1>("global");
	let importScopeId = $state("");

	// Library filter & upsert form
	let kindFilterRaw = $state<"" | LibraryKindV1>("");
	let itemId = $state("");
	let itemKind = $state<LibraryKindV1>("lorebook");
	let itemName = $state("");
	let itemScope = $state<LibraryScopeV1>("global");
	let itemScopeId = $state("");
	let itemEnabled = $state(true);
	let itemSortOrder = $state(0);
	let itemDataJson = $state('{"entries":[]}');

	// Story binding form
	let bindStoryId = $state("story-root");
	let bindPresetId = $state("lib-preset-default");
	let bindLorebookIds = $state<string[]>([]);

	// Create story with greeting + swipe form
	let greetingTitle = $state("Rainy Bookstore");
	let greetingCharacterId = $state("person-yuna");
	let greetingAudienceRaw = $state("person-me, person-yuna");
	let greetingBody = $state("Welcome to the bookstore!");
	let alternateGreetingsRaw = $state("Rainy evening, isn't it?\nCare for some poetry?");
	let swipeStoryId = $state("story-root");
	let swipeSeq = $state("1");
	let swipeIndex = $state(0);

	// Regex & lint preview form
	let regexStoryId = $state("story-root");
	let regexCharName = $state("Yuna");
	let regexUserName = $state("User");
	let regexPlacement = $state("ai_output");
	let regexTarget = $state("stored");
	let regexSampleText = $state(phase3Fixtures.regexPreviewInput.sampleText);
	let regexApplyLint = $state(true);

	let activePresets = $derived(phase3.libraryItems.filter(i => i.kind === "preset" && i.deletedAtMs === null));
	let activeLorebooks = $derived(phase3.libraryItems.filter(i => i.kind === "lorebook" && i.deletedAtMs === null));

	$effect(() => {
		if (phase1.activeStoryId && !phase1.stories.some(s => s.id === bindStoryId)) {
			bindStoryId = phase1.activeStoryId;
		}
	});

	$effect(() => {
		if (phase3.binding && phase3.binding.storyId === bindStoryId) {
			bindPresetId = phase3.binding.presetId ?? "";
			bindLorebookIds = [...phase3.binding.lorebookIds];
		}
	});

	async function handleFileImport(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		const result = await phase3.importTavernFile(file, importScope, importScopeId.trim() || null);
		input.value = "";
		if (result?.createdPerson) {
			await phase1.refreshStoryState();
		}
	}

	async function handleSampleV2Import() {
		const result = await phase3.importTavernAsset(phase3Fixtures.tavernImportInput);
		if (result?.createdPerson) {
			await phase1.refreshStoryState();
		}
	}

	async function handleFilterChange() {
		await phase3.refreshLibrary(kindFilterRaw === "" ? null : kindFilterRaw, phase3.includeDeleted);
	}

	async function handleToggleDeleted() {
		await phase3.refreshLibrary(kindFilterRaw === "" ? null : kindFilterRaw, !phase3.includeDeleted);
	}

	function loadItemForEdit(item: LibraryItem) {
		itemId = item.id;
		itemKind = item.kind;
		itemName = item.name;
		itemScope = item.scope;
		itemScopeId = item.scopeId ?? "";
		itemEnabled = item.enabled;
		itemSortOrder = item.sortOrder;
		itemDataJson = item.dataJson;
	}

	function clearItemForm() {
		itemId = "";
		itemName = "";
		itemScopeId = "";
		itemEnabled = true;
		itemSortOrder = phase3.libraryItems.length;
		itemDataJson = '{"entries":[]}';
	}

	async function handleUpsertItem(e: SubmitEvent) {
		e.preventDefault();
		if (!itemName.trim()) return;
		const saved = await phase3.upsertLibraryItem({
			id: itemId || null,
			kind: itemKind,
			name: itemName,
			scope: itemScope,
			scopeId: itemScopeId || null,
			enabled: itemEnabled,
			sortOrder: Number(itemSortOrder),
			dataJson: itemDataJson,
			rawJson: itemDataJson,
		});
		if (saved) clearItemForm();
	}

	async function handleToggleItemEnabled(item: LibraryItem) {
		await phase3.upsertLibraryItem({
			id: item.id,
			kind: item.kind,
			name: item.name,
			scope: item.scope,
			scopeId: item.scopeId,
			enabled: !item.enabled,
			sortOrder: item.sortOrder,
			dataJson: item.dataJson,
			rawJson: item.rawJson,
		});
	}

	async function handleSoftDelete(id: string) {
		await phase3.softDeleteLibraryItem(id);
		if (bindStoryId) await phase3.getStoryBinding(bindStoryId);
	}

	function toggleLorebookSelection(id: string) {
		if (bindLorebookIds.includes(id)) {
			bindLorebookIds = bindLorebookIds.filter(x => x !== id);
		} else {
			bindLorebookIds = [...bindLorebookIds, id];
		}
	}

	async function handleLoadBinding() {
		if (!bindStoryId.trim()) return;
		await phase3.getStoryBinding(bindStoryId);
	}

	async function handleBindLibrary(e: SubmitEvent) {
		e.preventDefault();
		if (!bindStoryId.trim()) return;
		await phase3.bindStoryLibrary({
			storyId: bindStoryId,
			presetId: bindPresetId || null,
			lorebookIds: bindLorebookIds,
		});
		await phase1.refreshStoryState(bindStoryId);
	}

	async function handleCreateWithGreeting(e: SubmitEvent) {
		e.preventDefault();
		if (!greetingTitle.trim() || !greetingCharacterId.trim() || !greetingBody.trim()) return;
		const alternateGreetings = alternateGreetingsRaw
			.split(/\r?\n/)
			.map(line => line.trim())
			.filter(Boolean);
		const timeline = await phase3.createStoryWithGreeting({
			story: {
				id: null,
				title: greetingTitle,
				personaId: "person-me",
				clockDriver: "realtime",
				initialClockAtMs: Date.now().toString(),
				clockCapHours: 72,
				metaJson: "{}",
			},
			characterId: greetingCharacterId,
			audienceIds: parseCsvIds(greetingAudienceRaw),
			greetingBody,
			alternateGreetings,
		});
		if (timeline) {
			swipeStoryId = timeline.story.id;
			swipeSeq = timeline.events[0]?.seq ?? "1";
			swipeIndex = 0;
			bindStoryId = timeline.story.id;
			await phase1.refreshStoryState(timeline.story.id);
		}
	}

	async function handleSelectSwipe() {
		if (!swipeStoryId.trim() || !swipeSeq.trim()) return;
		await phase3.selectSwipe(swipeStoryId, swipeSeq, Number(swipeIndex));
		await phase1.refreshStoryState(swipeStoryId);
	}

	function toggleThinkSample() {
		if (regexSampleText.includes("<think>")) {
			regexSampleText = "Hello [OOC: ignore me]!";
		} else {
			regexSampleText = phase3Fixtures.regexPreviewInput.sampleText;
		}
	}

	async function handlePreviewRegex(e: SubmitEvent) {
		e.preventDefault();
		await phase3.previewRegex({
			storyId: regexStoryId || null,
			characterName: regexCharName,
			userName: regexUserName,
			placement: regexPlacement,
			target: regexTarget,
			sampleText: regexSampleText,
			applyResponseLint: regexApplyLint,
		});
	}
</script>

<div class="tab-grid">
	<div class="two-col">
		<section>
			<header>
				<h2>SillyTavern Import</h2>
				<button type="button" disabled={disabled || phase3.importBusy} onclick={handleSampleV2Import}>
					Import Sample V2 Card (Yuna)
				</button>
			</header>
			{#if phase3.importError}<p role="alert" class="error">{phase3.importError}</p>{/if}
			{#if phase3.importNotice}<p role="status">{phase3.importNotice}</p>{/if}
			<div class="row">
				<label class="field compact">
					<span>Scope</span>
					<select aria-label="Import scope" bind:value={importScope} {disabled}>
						<option value="global">global</option>
						<option value="character">character</option>
						<option value="story">story</option>
					</select>
				</label>
				<label class="field">
					<span>Scope ID (optional)</span>
					<input aria-label="Import scope ID" placeholder="person-id or story-id" bind:value={importScopeId} {disabled} />
				</label>
			</div>
			<label class="field">
				<span>PNG / JSON Card, Preset, Lorebook, or Regex File</span>
				<input
					type="file"
					aria-label="Tavern asset file"
					accept=".json,.png,application/json,image/png"
					disabled={disabled || phase3.importBusy}
					onchange={handleFileImport}
				/>
			</label>
			{#if phase3.lastImportResult}
				<dl class="metrics">
					<dt>detectedKind</dt><dd>{phase3.lastImportResult.detectedKind}</dd>
					<dt>createdPerson</dt><dd>{phase3.lastImportResult.createdPerson ? `${phase3.lastImportResult.createdPerson.name} (${phase3.lastImportResult.createdPerson.id})` : "—"}</dd>
					<dt>createdItems</dt><dd>{phase3.lastImportResult.createdItems.length}</dd>
					<dt>alternateGreetingCount</dt><dd>{phase3.lastImportResult.alternateGreetingCount}</dd>
				</dl>
			{/if}
		</section>

		<section>
			<header>
				<h2>Active Story Library Binding</h2>
				<button type="button" disabled={disabled || phase3.bindingBusy} onclick={handleLoadBinding}>Load Binding</button>
			</header>
			{#if phase3.bindingError}<p role="alert" class="error">{phase3.bindingError}</p>{/if}
			{#if phase3.bindingNotice}<p role="status">{phase3.bindingNotice}</p>{/if}
			<form class="stack" onsubmit={handleBindLibrary}>
				<div class="row">
					<label class="field">
						<span>Story</span>
						<select aria-label="Binding story ID" bind:value={bindStoryId} {disabled} onchange={handleLoadBinding}>
							{#each phase1.stories as story (story.id)}
								<option value={story.id}>{story.title} ({story.id})</option>
							{:else}
								<option value="story-root">story-root</option>
							{/each}
						</select>
					</label>
					<label class="field">
						<span>Preset</span>
						<select aria-label="Binding preset ID" bind:value={bindPresetId} {disabled}>
							<option value="">(none / fallback)</option>
							{#each activePresets as preset (preset.id)}
								<option value={preset.id}>{preset.name} ({preset.id})</option>
							{/each}
						</select>
					</label>
				</div>
				<div class="lore-checks">
					<small>Lorebooks:</small>
					{#each activeLorebooks as book (book.id)}
						<label class="check">
							<input
								type="checkbox"
								checked={bindLorebookIds.includes(book.id)}
								onchange={() => toggleLorebookSelection(book.id)}
								{disabled}
							/>
							{book.name} ({book.id})
						</label>
					{:else}
						<small>No active lorebooks</small>
					{/each}
				</div>
				<div class="row">
					<button type="submit" disabled={disabled || phase3.bindingBusy}>Bind Library</button>
				</div>
			</form>
			{#if phase3.binding}
				<dl class="metrics">
					<dt>storyId</dt><dd>{phase3.binding.storyId}</dd>
					<dt>presetId</dt><dd>{phase3.binding.presetId ?? "null"}</dd>
					<dt>lorebookIds</dt><dd>{phase3.binding.lorebookIds.join(", ") || "—"}</dd>
					<dt>fallbackPresetUsed</dt>
					<dd><span class="badge" data-warn={phase3.binding.fallbackPresetUsed}>{String(phase3.binding.fallbackPresetUsed)}</span></dd>
					<dt>cacheEpoch</dt><dd>{phase3.binding.cacheEpoch}</dd>
				</dl>
			{/if}
		</section>
	</div>

	<section>
		<header>
			<h2>Library Items <small>{phase3.libraryItems.length}</small></h2>
			<div class="row">
				<select aria-label="Library kind filter" bind:value={kindFilterRaw} onchange={handleFilterChange} {disabled}>
					<option value="">All kinds</option>
					<option value="preset">preset</option>
					<option value="lorebook">lorebook</option>
					<option value="regex">regex</option>
					<option value="quick_reply">quick_reply</option>
				</select>
				<label class="check">
					<input type="checkbox" checked={phase3.includeDeleted} onchange={handleToggleDeleted} {disabled} />
					Include deleted
				</label>
				<button type="button" disabled={disabled || phase3.libraryBusy} onclick={handleFilterChange}>Refresh</button>
			</div>
		</header>
		{#if phase3.libraryError}<p role="alert" class="error">{phase3.libraryError}</p>{/if}
		{#if phase3.libraryNotice}<p role="status">{phase3.libraryNotice}</p>{/if}

		<form class="stack" onsubmit={handleUpsertItem}>
			<div class="row">
				<input aria-label="Library item ID" placeholder="ID (auto)" bind:value={itemId} {disabled} />
				<select aria-label="Library item kind" bind:value={itemKind} {disabled}>
					<option value="preset">preset</option>
					<option value="lorebook">lorebook</option>
					<option value="regex">regex</option>
					<option value="quick_reply">quick_reply</option>
				</select>
				<input aria-label="Library item name" placeholder="Name" bind:value={itemName} {disabled} />
				<select aria-label="Library item scope" bind:value={itemScope} {disabled}>
					<option value="global">global</option>
					<option value="character">character</option>
					<option value="story">story</option>
				</select>
				<input aria-label="Library item scope ID" placeholder="scopeId" bind:value={itemScopeId} {disabled} />
				<input type="number" class="num" aria-label="Library item sort order" bind:value={itemSortOrder} {disabled} />
				<label class="check"><input type="checkbox" bind:checked={itemEnabled} {disabled} /> Enabled</label>
			</div>
			<div class="row">
				<textarea rows="2" aria-label="Library item dataJson" bind:value={itemDataJson} {disabled}></textarea>
			</div>
			<div class="row">
				<button type="submit" disabled={disabled || phase3.libraryBusy}>Save Library Item</button>
				<button type="button" {disabled} onclick={clearItemForm}>Clear Form</button>
			</div>
		</form>

		<ul class="compact-list">
			{#each phase3.libraryItems as item (item.id)}
				<li class:deleted={item.deletedAtMs !== null}>
					<div class="item-meta">
						<code>{item.id}</code>
						<span class="badge">{item.kind}</span>
						<strong>{item.name}</strong>
						<small>scope={item.scope}{item.scopeId ? `:${item.scopeId}` : ""} · order={item.sortOrder} · enabled={String(item.enabled)}</small>
						{#if item.deletedAtMs !== null}<span class="badge" data-warn="true">deleted</span>{/if}
					</div>
					<div class="row">
						<button type="button" disabled={disabled || item.deletedAtMs !== null} onclick={() => loadItemForEdit(item)}>Edit</button>
						<button type="button" disabled={disabled || phase3.libraryBusy || item.deletedAtMs !== null} onclick={() => handleToggleItemEnabled(item)}>
							{item.enabled ? "Disable" : "Enable"}
						</button>
						<button type="button" disabled={disabled || phase3.libraryBusy || item.deletedAtMs !== null} onclick={() => handleSoftDelete(item.id)}>
							Soft Delete
						</button>
					</div>
				</li>
			{:else}
				<li><small>No library items found</small></li>
			{/each}
		</ul>
	</section>

	<div class="two-col">
		<section>
			<header><h2>Create Story with Alternate Greetings & Swipe</h2></header>
			{#if phase3.swipeError}<p role="alert" class="error">{phase3.swipeError}</p>{/if}
			{#if phase3.swipeNotice}<p role="status">{phase3.swipeNotice}</p>{/if}
			<form class="stack" onsubmit={handleCreateWithGreeting}>
				<div class="row">
					<input aria-label="Greeting story title" placeholder="Story title" bind:value={greetingTitle} {disabled} />
					<input aria-label="Greeting character ID" placeholder="person-yuna" bind:value={greetingCharacterId} {disabled} />
					<input aria-label="Greeting audience IDs" placeholder="person-me, person-yuna" bind:value={greetingAudienceRaw} {disabled} />
				</div>
				<textarea rows="2" aria-label="Primary greeting body" placeholder="First greeting..." bind:value={greetingBody} {disabled}></textarea>
				<textarea rows="2" aria-label="Alternate greetings" placeholder="One alternate greeting per line..." bind:value={alternateGreetingsRaw} {disabled}></textarea>
				<div class="row">
					<button type="submit" disabled={disabled || phase3.swipeBusy}>Create Story with Greeting</button>
				</div>
			</form>

			<div class="divider"></div>
			<div class="row">
				<input aria-label="Swipe story ID" placeholder="storyId" bind:value={swipeStoryId} {disabled} />
				<input aria-label="Swipe seq" placeholder="seq" class="num" bind:value={swipeSeq} {disabled} />
				<input type="number" min="0" aria-label="Swipe index" class="num" bind:value={swipeIndex} {disabled} />
				<button type="button" disabled={disabled || phase3.swipeBusy} onclick={handleSelectSwipe}>Select Swipe</button>
			</div>
			{#if phase3.lastSwipedEvent}
				<pre class="preview-box" aria-label="Active greeting event">{phase3.lastSwipedEvent.body}</pre>
			{/if}
		</section>

		<section>
			<header>
				<h2>Regex & Response Lint Preview</h2>
				<button type="button" {disabled} onclick={toggleThinkSample}>Toggle &lt;think&gt; Sample</button>
			</header>
			{#if phase3.regexError}<p role="alert" class="error">{phase3.regexError}</p>{/if}
			<form class="stack" onsubmit={handlePreviewRegex}>
				<div class="row">
					<input aria-label="Regex story ID" placeholder="storyId" bind:value={regexStoryId} {disabled} />
					<input aria-label="Regex character name" placeholder="char" bind:value={regexCharName} {disabled} />
					<input aria-label="Regex user name" placeholder="user" bind:value={regexUserName} {disabled} />
				</div>
				<div class="row">
					<select aria-label="Regex placement" bind:value={regexPlacement} {disabled}>
						<option value="ai_output">ai_output</option>
						<option value="user_input">user_input</option>
						<option value="world_info">world_info</option>
						<option value="prompt">prompt</option>
					</select>
					<select aria-label="Regex target" bind:value={regexTarget} {disabled}>
						<option value="stored">stored</option>
						<option value="prompt">prompt</option>
					</select>
					<label class="check">
						<input type="checkbox" aria-label="Apply response lint" bind:checked={regexApplyLint} {disabled} />
						applyResponseLint (&lt;think&gt; strip)
					</label>
				</div>
				<textarea rows="3" aria-label="Regex sample text" bind:value={regexSampleText} {disabled}></textarea>
				<div class="row">
					<button type="submit" disabled={disabled || phase3.regexBusy}>Preview Regex</button>
				</div>
			</form>
			{#if phase3.regexPreview}
				<dl class="metrics">
					<dt>outputText</dt><dd><code aria-label="Regex output text">{phase3.regexPreview.outputText}</code></dd>
					<dt>appliedRuleCount</dt><dd>{phase3.regexPreview.appliedRuleCount}</dd>
					<dt>skippedRuleCount</dt><dd>{phase3.regexPreview.skippedRuleCount}</dd>
				</dl>
			{/if}
		</section>
	</div>
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	.stack { display: grid; gap: 8px; margin-bottom: 10px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row, .lore-checks { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small, dt { font-size: 12px; color: #a4afc4; }
	.field { display: grid; gap: 3px; flex: 1; min-width: 140px; font-size: 12px; color: #a4afc4; }
	.field.compact { flex: 0 1 120px; min-width: 100px; }
	.num { width: 82px; flex: 0 0 82px; }
	.check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: #a4afc4; }
	input:not([type="checkbox"]), select, textarea, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select, textarea { background: #12151d; min-width: 0; }
	textarea { width: 100%; box-sizing: border-box; resize: vertical; font: 12px/1.45 ui-monospace, Consolas, monospace; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled { opacity: 0.5; }
	.compact-list { list-style: none; padding: 8px; margin: 0; background: #12151d; border-radius: 6px; display: grid; gap: 8px; max-height: 280px; overflow: auto; }
	.compact-list li { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 12px; flex-wrap: wrap; }
	.compact-list li.deleted { opacity: 0.65; }
	.item-meta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; flex: 1; min-width: 220px; }
	.metrics { display: grid; grid-template-columns: auto 1fr; gap: 4px 12px; margin: 8px 0 0; font: 12px/1.5 ui-monospace, Consolas, monospace; }
	.metrics dd { margin: 0; overflow-wrap: anywhere; }
	.badge { display: inline-block; padding: 2px 7px; border-radius: 5px; background: #2a303c; color: #a4afc4; font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
	.badge[data-warn="true"] { color: #f6c474; background: #3c3018; }
	.divider { border-top: 1px solid #303542; margin: 10px 0; }
	.preview-box { margin: 8px 0 0; padding: 8px; background: #12151d; border: 1px solid #303542; border-radius: 6px; white-space: pre-wrap; font: 12px/1.5 ui-monospace, Consolas, monospace; }
	.error { color: #ff9c9c; margin: 4px 0; }
	p[role="status"] { color: #91c1ff; margin: 4px 0; }
	@media (max-width: 900px) { .two-col { grid-template-columns: 1fr; } }
</style>
