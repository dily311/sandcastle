<script lang="ts">
	import { untrack } from "svelte";
	import type {
		StoryRecordV1_Serialize as Story,
		UserScriptItemV1_Serialize as ScriptItem,
		UserScriptListV1_Serialize as ScriptList,
		UserScriptRunV1_Serialize as ScriptRun,
	} from "$/lib/bindings";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { useApp } from "../state.svelte";
	import Panel from "./Panel.svelte";
	import StoryScriptEditor from "./StoryScriptEditor.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	let list = $state.raw<ScriptList | null>(null);
	let runs = $state.raw<ScriptRun[]>([]);
	let editing = $state<ScriptItem | "new" | null>(null);

	const newUuid = () =>
		typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
			? crypto.randomUUID()
			: "00000000-0000-4000-8000-" + Math.random().toString(16).slice(2, 14).padEnd(12, "0");

	const stamp = $derived(`${app.changes}:${story.updatedAtMs}:${app.personaEpoch}`);
	let shown = untrack(() => app.personaEpoch);
	$effect(() => {
		void stamp;
		untrack(() => {
			if (shown !== app.personaEpoch) {
				shown = app.personaEpoch;
				list = null;
				runs = [];
			}
			void load();
		});
	});

	async function load() {
		const epoch = app.personaEpoch;
		try {
			const [found, history] = await Promise.all([
				app.commands.userScriptListV1({ storyId: story.id }),
				app.commands.userScriptListRunsV1({ storyId: story.id, channel: null, limit: 30 }),
			]);
			if (epoch === app.personaEpoch) {
				list = found;
				runs = history;
			}
		} catch (error) {
			if (epoch === app.personaEpoch) showError(t("error.load"), error);
		}
	}

	async function setPaused(paused: boolean) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptSetStoryPauseV1({
				storyId: story.id,
				paused,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function toggleEnabled(item: ScriptItem, enabled: boolean) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptUpsertV1({
				storyId: story.id,
				scriptId: item.id,
				name: item.name,
				enabled,
				sortOrder: item.sortOrder,
				data: item.data,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function setApproval(item: ScriptItem, approve: boolean) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptSetApprovalV1({
				storyId: story.id,
				scriptId: item.id,
				approve,
				expectedSha256: item.currentSha256,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function runManual(item: ScriptItem) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.sealed();
			const out = await app.commands.userScriptRunManualV1({
				storyId: story.id,
				scriptId: item.id,
				channel: "scene",
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			const first = out.results[0];
			if (first) showInfo(`${item.name}: ${first.status}`);
			app.touch();
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function duplicate(item: ScriptItem) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptUpsertV1({
				storyId: story.id,
				scriptId: null,
				name: `${item.name} (${t("storyScripts.duplicate")})`,
				enabled: false,
				sortOrder: (list?.scripts.length ?? 0) * 10,
				data: { ...item.data, logicalId: newUuid() },
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function move(index: number, delta: -1 | 1) {
		const scripts = list?.scripts ?? [];
		const target = index + delta;
		if (target < 0 || target >= scripts.length) return;
		const a = scripts[index];
		const b = scripts[target];
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			const orderA = b.sortOrder === a.sortOrder ? target * 10 : b.sortOrder;
			const orderB = b.sortOrder === a.sortOrder ? index * 10 : a.sortOrder;
			await app.commands.userScriptUpsertV1({
				storyId: story.id,
				scriptId: a.id,
				name: a.name,
				enabled: a.enabled,
				sortOrder: orderA,
				data: a.data,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await app.commands.userScriptUpsertV1({
				storyId: story.id,
				scriptId: b.id,
				name: b.name,
				enabled: b.enabled,
				sortOrder: orderB,
				data: b.data,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function remove(item: ScriptItem) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptDeleteV1({
				storyId: story.id,
				scriptId: item.id,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function addStarter() {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptUpsertV1({
				storyId: story.id,
				scriptId: null,
				name: t("storyScripts.starter"),
				enabled: true,
				sortOrder: (list?.scripts.length ?? 0) * 10,
				data: {
					schemaVersion: 1,
					logicalId: newUuid(),
					language: "stscript",
					hooks: ["day_changed"],
					channels: ["scene"],
					watchVars: [],
					permissions: {
						readVars: ["체력"],
						writeVars: ["체력"],
						injectPrompt: false,
						emitNotice: true,
						emitNarrate: false,
						suggestDraft: false,
						blockSend: false,
					},
					code: "/getvar 체력 | /add {{pipe}} 40 | /min {{pipe}} 100 | /setvar key=체력 {{pipe}}",
				},
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
</script>

<Panel>
	<section>
		<h2>{t("storyScripts.title")}</h2>
		<p class="note">{t("storyScripts.help")}</p>
		{#if list}
			<div class="pause">
				<span>{t("storyScripts.pauseAll")}</span>
				<Switch label={t("storyScripts.pauseAll")} checked={list.scriptsPaused} onchange={setPaused} />
			</div>
		{/if}
		<div class="bar">
			<Button look="primary" onclick={() => (editing = "new")}>
				<Icon name="plus" small />{t("storyScripts.new")}
			</Button>
			<Button onclick={() => void addStarter()}>{t("storyScripts.starter")}</Button>
		</div>
	</section>

	{#if list?.scripts.length}
		<section aria-label={t("storyScripts.title")}>
			<div class="cards">
				{#each list.scripts as item, index (item.id)}
					<article class="card">
						<div class="head">
							<div class="meta">
								<strong>{item.name}</strong>
								<span class="sub">
									{item.data.language} · {item.data.hooks.map(h => t(`storyScripts.hook.${h}` as TextKey)).join(", ")}
								</span>
							</div>
							<Switch label={item.name} checked={item.enabled} onchange={on => void toggleEnabled(item, on)} />
						</div>
						<div class="badges">
							<span class="badge" class:ok={item.approved} class:warn={!item.approved}>
								{item.approved ? t("storyScripts.approved") : item.needsReapproval ? t("storyScripts.needsReapproval") : t("storyScripts.unapproved")}
							</span>
							{#if item.lastRun}
								<span class="badge">{item.lastRun.status}</span>
							{/if}
						</div>
						<div class="actions">
							{#if item.approved}
								<Button onclick={() => void setApproval(item, false)}>{t("storyScripts.revoke")}</Button>
							{:else}
								<Button look="primary" onclick={() => void setApproval(item, true)}>{t("storyScripts.approve")}</Button>
							{/if}
							{#if item.approved && item.data.hooks.includes("manual")}
								<Button onclick={() => void runManual(item)}>{t("storyScripts.runNow")}</Button>
							{/if}
							<IconButton icon="edit" label={t("storyScripts.editTitle")} onclick={() => (editing = item)} />
							<IconButton icon="copy" label={t("storyScripts.duplicate")} onclick={() => void duplicate(item)} />
							<IconButton icon="up" label={t("storyScripts.moveUp")} disabled={index === 0} onclick={() => void move(index, -1)} />
							<IconButton icon="down" label={t("storyScripts.moveDown")} disabled={index === list.scripts.length - 1} onclick={() => void move(index, 1)} />
							<IconButton icon="trash" label={t("stories.deleteConfirm")} onclick={() => void remove(item)} />
						</div>
					</article>
				{/each}
			</div>
		</section>
	{:else if list}
		<EmptyState icon="code" title={t("storyScripts.none")} body={t("storyScripts.noneHelp")} />
	{/if}

	<hr />
	<section aria-label={t("storyScripts.runsTitle")}>
		<h2>{t("storyScripts.runsTitle")}</h2>
		{#if runs.length}
			<div class="runs">
				{#each runs as run (run.id)}
					<div class="run">
						<span class="badge">{run.status}</span>
						<span>{t(`storyScripts.hook.${run.hook}` as TextKey)}</span>
						<span class="sub">{run.channel} · {run.durationMs}ms</span>
					</div>
				{/each}
			</div>
		{:else}
			<p class="note">{t("storyScripts.noRuns")}</p>
		{/if}
	</section>
</Panel>

{#if editing}
	<StoryScriptEditor
		storyId={story.id}
		item={editing === "new" ? null : editing}
		sortOrder={(list?.scripts.length ?? 0) * 10}
		onsave={load}
		onclose={() => (editing = null)}
	/>
{/if}

<style>
	.pause {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-body);
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.cards,
	.runs {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-10);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.head {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.meta {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
	}
	.sub {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.badges,
	.actions,
	.run {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
	}
	.badge {
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text);
		font: var(--text-caption);
		font-weight: var(--weight-strong);
	}
	.badge.ok {
		background-color: var(--color-accent-soft);
	}
	.badge.warn {
		color: var(--color-danger-text);
	}
</style>
