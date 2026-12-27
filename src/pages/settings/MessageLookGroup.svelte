<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent, FaceShapeV1 as Shape, MessageLookV1_Serialize as Look, MessageStyleV1 as Style } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Entry from "$/pages/story/Entry.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	/** How messages stand in every story, with two of them to look at. */
	let { look }: { look: Look } = $props();
	const app = useApp();
	const styles: Style[] = ["theme", "plain", "card", "bubble", "stage", "script"];
	const speeches = ["plain", "bar", "underline", "bold"] as const;
	const names = ["plain", "line", "marker"] as const;
	const shapes: Shape[] = ["circle", "rounded", "portrait", "none"];
	const faces = ["characterFace", "personaFace"] as const;
	const shown = ["showTime", "showNumber", "showTokens"] as const;
	const change = (patch: Partial<Look>) => app.change({ messageLook: { ...look, ...patch } });

	const DAY = 86_400_000;
	const sample = (seq: string, kind: string, actorId: string | null, actorName: string, body: string, days: number): StoryEvent => {
		const at = String(Date.now() - days * DAY);
		return { storyId: "", ownerStoryId: "", seq, uid: seq, originUid: null, atMs: at, realAtMs: at, channel: "scene", kind, actorId, actorName, place: null, body, audienceIds: [], metaJson: "{}", deleted: false, purged: false, rev: "1" };
	};
	const character = $derived(app.people.find(p => p.kind === "character"));
	const samples = $derived([
		{ event: sample("-1", "assistant", character?.id ?? null, character?.name ?? t("messages.character"), t("messages.sampleTheirs"), 13), number: 4, tokens: 31 },
		{ event: sample("-2", "user", app.persona?.id ?? null, app.persona?.name ?? t("messages.persona"), t("messages.sampleMine"), 1), number: 5, tokens: 12 },
	]);
</script>

<Group title={t("messages.title")}>
	<div class="sample" role="group" aria-label={t("messages.sample")} inert>
		{#each samples as { event, number, tokens } (event.seq)}
			<Entry {event} mine={event.kind === "user"} time={false} number={look.showNumber ? number : null} tokens={look.showTokens ? tokens : null} />
		{/each}
	</div>
	<Row label={t("messages.style")} help={t("messages.styleHelp")}><Select label={t("messages.style")} value={look.style} options={styles.map(value => ({ value, label: t(`messages.style.${value}`) }))} onchange={style => change({ style })} /></Row>
	<Row label={t("messages.speech")} help={t("messages.speechHelp")}><Select label={t("messages.speech")} value={look.speech} options={speeches.map(value => ({ value, label: t(`messages.speech.${value}`) }))} onchange={speech => change({ speech })} /></Row>
	<Row label={t("messages.names")}><Select label={t("messages.names")} value={look.names} options={names.map(value => ({ value, label: t(`messages.names.${value}`) }))} onchange={names => change({ names })} /></Row>
	{#each faces as face (face)}
		<Row label={t(`messages.${face}`)}><Select label={t(`messages.${face}`)} value={look[face]} options={shapes.map(value => ({ value, label: t(`messages.face.${value}`) }))} onchange={shape => change({ [face]: shape })} /></Row>
	{/each}
	{#each shown as part (part)}
		<Row label={t(`messages.${part}`)} help={t(`messages.${part}Help`)}><Switch label={t(`messages.${part}`)} checked={look[part]} onchange={on => change({ [part]: on })} /></Row>
	{/each}
</Group>

<style>
	.sample {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
		margin: var(--space-12) 0;
		padding: var(--space-16);
		border-radius: var(--radius-control);
		background: var(--color-chat);
	}
</style>
