<script lang="ts">
	import Badge from "$/ui/Badge.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Picker from "$/ui/Picker.svelte";
	import { type Asked, kinds } from "./imports.svelte";
	import RegexBridgeDialog from "./side/RegexBridgeDialog.svelte";
	import { useApp } from "./state.svelte";

	/** What a file is asked about, how far it is, and what came of it. */
	const app = useApp();
	const { imports } = app;
	/** Going on without being watched. */
	let hidden = $state(false);
	let selectedConflict = $state("");
	$effect(() => { void imports.conflict; selectedConflict = ""; });
	let converting = $state.raw<{ itemId: string; scriptIndex: number } | null>(null);
	let converted = $state<string[]>([]);
	$effect(() => {
		if (!imports.now) hidden = false;
	});
	$effect(() => {
		void imports.report;
		converting = null;
		converted = [];
	});
	const share = $derived(imports.now?.total ? Math.min(100, Math.round((imports.now.done / imports.now.total) * 100)) : null);
	const of = (kind: "persona" | "character") => app.people.filter(p => p.kind === kind);
	const placeholder = "__import_missing_person__";
	let who = $state({ personaId: "", characterId: "" });
	function guess({ user, character }: Asked) {
		const named = (kind: "persona" | "character", name: string) => of(kind).filter(p => p.name === name);
		const personas = named("persona", user);
		const characters = named("character", character);
		who = { personaId: personas.length === 1 ? personas[0].id : personas.length > 1 ? "" : placeholder, characterId: characters.length === 1 ? characters[0].id : characters.length > 1 ? "" : placeholder };
	}
	$effect(() => {
		if (imports.asked) guess(imports.asked);
	});
	function open(page: "characters" | "stories") {
		const { people, stories } = imports.report!;
		imports.close();
		if (page === "stories") app.router.go(stories.length === 1 ? { page: "story", id: stories[0] } : { page });
		else app.router.go({ page, id: people.length === 1 ? people[0] : undefined });
	}
</script>

{#if imports.scan}
	{@const scan = imports.scan}
	<Dialog title={scan.file} onclose={() => scan.answer(null)}>
		<ul aria-label={t("tavern.folderPreview")}>
			{#each Object.entries(scan.folders) as [folder, count]}
				<li class="folder"><span>{folder}</span><small>{count}</small></li>
			{/each}
		</ul>
		<div class="actions">
			<Button onclick={() => scan.answer(null)}>{t("tavern.skip")}</Button>
			<Button onclick={() => scan.answer("new")}>{t("tavern.addAllNew")}</Button>
			<Button look="primary" onclick={() => scan.answer("merge")}>{t("tavern.mergeFiles")}</Button>
		</div>
	</Dialog>
{:else if imports.conflict}
	{@const conflict = imports.conflict}
	{@const eligible = conflict.kind === "chat" ? conflict.matches.filter(match => match.chatReplaceToken) : conflict.matches}
	<Dialog title={t("tavern.conflict")} onclose={() => conflict.answer(null)}>
		<p>{t(conflict.kind === "chat" ? "tavern.chatConflictBody" : conflict.kind === "persona_fallback" ? "tavern.personaFallbackBody" : conflict.matches.length ? "tavern.conflictBody" : "tavern.archiveRepeatedBody", { file: conflict.file })}</p>
		{#if conflict.kind === "chat" && eligible.length < conflict.matches.length}<p>{t("tavern.chatReplaceBlocked")}</p>{/if}
		{#if eligible.length}<Picker label={t("tavern.conflictTarget")} value={selectedConflict} options={eligible.map(match => ({ value: match.id, label: `${match.name} · ${new Date(Number(match.updatedAtMs)).toLocaleString()}`, detail: match.id, person: app.person(match.id) ?? undefined }))} onchange={id => (selectedConflict = id)} />{/if}
		<div class="actions">
			<Button onclick={() => conflict.answer(null)}>{t("tavern.skip")}</Button>
			<Button look="primary" onclick={() => conflict.answer("new")}>{t("tavern.keepBoth")}</Button>
			{#if eligible.length}<Button disabled={!selectedConflict} onclick={() => { const match = eligible.find(candidate => candidate.id === selectedConflict); if (match) conflict.answer(match); }}>{t(conflict.kind === "chat" ? "tavern.replaceKeepPrevious" : conflict.kind === "persona_fallback" ? "tavern.reusePersona" : "tavern.overwrite")}</Button>{/if}
		</div>
	</Dialog>
{:else if imports.asked}
	{@const asked = imports.asked}
	<Dialog title={t("tavern.whose")} onclose={() => asked.answer(null)}>
		<p>{t("tavern.whoseBody", { file: asked.file, user: asked.user || "?", character: asked.character || "?" })}</p>
		{#if asked.replacement}<p>{t("tavern.chatReplaceConfirm", { name: asked.replacement.name })}</p>{:else if asked.duplicateCount}<p>{t("tavern.chatDuplicate", { count: String(asked.duplicateCount) })}</p>{/if}
		{#each [["persona", "personaId", "story.persona"], ["character", "characterId", "tavern.character"]] as const as [kind, key, label] (key)}
			<div class="who"><span aria-hidden="true">{t(label)}</span><Picker label={t(label)} value={who[key]} options={[{ value: placeholder, label: t(kind === "persona" ? "tavern.missingPersona" : "tavern.missingCharacter") }, ...of(kind).map(p => ({ value: p.id, label: p.name, person: p }))]} onchange={id => (who[key] = id)} /></div>
		{/each}
		<div class="actions"><Button onclick={() => asked.answer(null)}>{t("tavern.skip")}</Button><Button look="primary" disabled={!who.personaId || !who.characterId || Boolean(asked.replacement && (who.personaId === placeholder || who.characterId === placeholder))} onclick={() => asked.answer({ personaId: who.personaId === placeholder ? null : who.personaId, characterId: who.characterId === placeholder ? null : who.characterId })}>{t(asked.replacement ? "tavern.replaceKeepPrevious" : asked.duplicateCount ? "tavern.keepBoth" : "tavern.bring")}</Button></div>
	</Dialog>
{:else if imports.now && !hidden}
	<Dialog title={t("people.importing")} onclose={() => (hidden = true)}>
		<p>{imports.now.file}</p>
		<progress max="100" value={share ?? undefined} aria-label={t("people.importing")}></progress>
	</Dialog>
{:else if imports.report}
	{@const { counts, people, stories, failed, statusCandidates } = imports.report}
	<Dialog title={t("tavern.done")} explicitClose={Boolean(imports.report?.statusCandidates.length)} onclose={imports.close}>
		<dl>
			{#each kinds.filter(kind => counts[kind]) as kind (kind)}<div><dt>{t(`tavern.${kind}`)}</dt><dd>{counts[kind].toLocaleString()}</dd></div>{/each}
		</dl>
		{#if failed.length}<p role="alert" class="wrong">{t("tavern.failed", { files: failed.join(", ") })}</p>{/if}
		{#if statusCandidates.length}
			<section class="candidates">
				<p class="notice">{t("regexBridge.importNotice", { count: String(statusCandidates.length) })}</p>
				<ul class="candidate-list">
					{#each statusCandidates as candidate (`${candidate.itemId}:${candidate.scriptIndex}`)}
						{@const key = `${candidate.itemId}:${candidate.scriptIndex}`}
						{@const done = candidate.alreadyConverted || converted.includes(key)}
						<li>
							<span class="candidate-name">
								{candidate.name}
								{#if done}<Badge tone="accent">{t("regexBridge.alreadyConverted")}</Badge>{/if}
							</span>
							<Button onclick={() => (converting = { itemId: candidate.itemId, scriptIndex: candidate.scriptIndex })}>{t("regexBridge.convert")}</Button>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		{#if counts.warnings.length}
			<details open>
				<summary>{t("tavern.left", { count: String(counts.warnings.length) })}</summary>
				<ul>{#each counts.warnings as warning, i (i)}<li>{warning}</li>{/each}</ul>
			</details>
		{/if}
		{#if !statusCandidates.length}
			<div class="actions">
				{#if people.length}<Button onclick={() => open("characters")}>{t("tavern.seePeople")}</Button>{/if}
				{#if stories.length}<Button onclick={() => open("stories")}>{t("tavern.seeStories")}</Button>{/if}
				<Button look="primary" onclick={imports.close}>{t("sync.fine")}</Button>
			</div>
		{/if}
	</Dialog>
{/if}
{#if converting}
	<RegexBridgeDialog
		itemId={converting.itemId}
		scriptIndex={converting.scriptIndex}
		onclose={() => (converting = null)}
		onconverted={result => {
			const key = `${result.sourceItemId}:${result.scriptIndex}`;
			if (!converted.includes(key)) converted = [...converted, key];
		}}
	/>
{/if}

<style>
	.folder { display: flex; justify-content: space-between; gap: var(--space-12); padding-block: var(--space-4); overflow-wrap: anywhere; }
	.folder small { color: var(--color-text-soft); }
	p,
	summary {
		color: var(--color-text-soft);
		font: var(--text-body);
		overflow-wrap: anywhere;
	}
	.wrong {
		color: var(--color-danger-text);
	}
	.who {
		display: grid;
		grid-template-columns: var(--width-label) minmax(0, 1fr);
		align-items: center;
		gap: var(--space-8);
	}
	progress {
		width: 100%;
		accent-color: var(--color-accent);
	}
	dl {
		margin: 0;
	}
	dl > div {
		display: flex;
		justify-content: space-between;
		min-height: var(--height-row);
	}
	dd {
		margin: 0;
		font-variant-numeric: tabular-nums;
	}
	summary {
		cursor: pointer;
	}
	ul {
		max-height: 12rem;
		margin: var(--space-8) 0 0;
		padding-left: var(--space-20);
		overflow-y: auto;
		color: var(--color-text-soft);
		font: var(--text-caption);
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
	.candidates {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	.notice {
		color: var(--color-text);
		font: var(--text-body);
	}
	.candidate-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		max-height: none;
		margin: 0;
		padding: 0;
		list-style: none;
		color: var(--color-text);
		font: var(--text-body);
	}
	.candidate-list li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.candidate-name {
		display: inline-flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
		font: var(--text-body-medium);
	}
</style>
