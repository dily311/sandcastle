<script lang="ts">
	import { drop } from "$/app/drop";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { isSlash, quickButtons, userScripts, type Place, type QuickButton } from "$/app/slash/commands";
	import StoryActions from "$/app/StoryActions.svelte";
	import QuickReplies from "$/app/slash/QuickReplies.svelte";
	import { createRunner } from "$/app/slash/runner.svelte";
	import { createSuggesting } from "$/app/slash/suggesting.svelte";
	import SlashMenu from "$/app/slash/SlashMenu.svelte";
	import AddCastDialog from "$/app/AddCastDialog.svelte";
	import { pick } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { EMPTY } from "$/app/unsent.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Select from "$/ui/Select.svelte";
	import type { Timeline } from "./timeline.svelte";
	import TranslationDialog from "./TranslationDialog.svelte";

	interface Props {
		story: Story;
		timeline: Timeline;
		/** Who answers. Everyone when null. */
		target: string | null;
		/** `literal` words go out as they are, never as a command. */
		send: (text: string, attachments?: string[], literal?: boolean) => Promise<boolean>;
		/** Left out where entries are not listed. */
		pickMany?: () => void;
		/** What a view of the story lets the person do besides writing. */
		more?: MenuItem[];
	}
	let { story, timeline, target = $bindable(), send, pickMany, more = [] }: Props = $props();
	const app = useApp();
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const choice = $derived(app.generation(story.id));
	const writing = $derived(timeline.writing);
	/** Where what is typed here is kept: this story's scene, as the persona of now writes in it. */
	const key = $derived(app.draftKey(story.id));
	/** What is typed. A draft shows here while it is written, and cannot be typed over. */
	const text = $derived(timeline.draft ?? app.unsent.get(key));
	const setText = (next: string) => app.unsent.set(key, next);
	const MOST = 4;
	const pictures = $derived(app.unsent.pictures(key));
	const setPictures = (next: string[]) => app.unsent.attach(key, next);
	let asking = $state(false);
	const media = $derived(app.settings?.media);
	let adding = $state(false);
	let field = $state<HTMLTextAreaElement>();

	const place = $derived<Place>({ app, storyId: story.id, channel: "scene", timeline, field: () => key });
	const runner = createRunner(() => place);
	const complete = (name: string) => (setText(`/${name} `), field?.focus());
	const suggesting = createSuggesting(() => (timeline.draft === null ? text : ""), () => "scene", complete);
	const persona = $derived(app.person(story.personaId));
	const hint = $derived(persona ? t("story.writeAs", { name: persona.name }) : t("story.input"));
	let actions = $state<StoryActions>();
	const about = $derived<MenuItem>({ label: t("menu.story"), icon: "dots", separated: true, items: actions?.items() ?? [] });
	const buttons = $derived(quickButtons(app, story.id));
	const scripts = $derived(userScripts(app, story.id));
	function press({ message, send: now }: QuickButton) {
		if (isSlash(message)) return void runner.run(message);
		if (now) return void send(message);
		const held = app.unsent.draft(key);
		const next = text.trim() ? `${text}\n${message}` : message;
		// Words that were only words stay so with a button's text beside them.
		if (held.literalDraft) app.unsent.write(key, next, { literalDraft: true });
		else setText(next);
		field?.focus();
	}

	async function submit() {
		if (writing || runner.running) return;
		const at = key;
		if (!app.unsent.draft(at).literalDraft && isSlash(text) && !pictures.length) {
			const script = text;
			setText("");
			return runner.run(script);
		}
		if (!(await app.releasePrivate(at, "scene"))) return;
		const kept = app.unsent.draft(at);
		// A picture alone still needs words to stand beside in the story.
		const body = kept.text.trim() || (kept.pictures.length ? t("story.showsPicture") : "");
		if (body && !(await app.beforeSend(story.id, "scene", body, at))) return;
		const since = app.personaEpoch;
		app.unsent.restore(at, EMPTY);
		if (await send(body, kept.pictures, kept.literalDraft)) return;
		if (since === app.personaEpoch && !app.unsent.get(at) && !app.unsent.pictures(at).length) app.unsent.restore(at, kept);
	}
	async function attach(files: File[]) {
		for (const file of files.filter(f => f.type.startsWith("image/")).slice(0, MOST - pictures.length)) {
			const sha = await app.savePicture(file, { storyId: story.id, channel: "scene" });
			if (sha) setPictures([...pictures, sha]);
		}
	}
	async function translate() {
		if (!media?.translation.enabled) return void (asking = true);
		const [at, since] = [key, app.personaEpoch];
		try {
			const [translated] = await app.commands.translateV1({ texts: [text], language: media.inputLanguage, refresh: false, storyId: story.id, ...app.fence() });
			// Words a translation wrote are words, never a command.
			if (since === app.personaEpoch) app.write(at, translated, { literalDraft: true });
		} catch (error) {
			if (since === app.personaEpoch) showError(t("error.translate"), error);
		}
	}
	const items = $derived<MenuItem[]>([
		{ label: t("compose.picture"), icon: "image", disabled: pictures.length >= MOST, run: async () => attach(await pick("image/*", true)) },
		{ label: t("compose.ghostwrite"), icon: "edit", disabled: writing, run: () => timeline.act("ghostwrite", text.trim()) },
		{ label: t("compose.translate"), icon: "translate", disabled: writing || !text.trim(), run: translate },
		...(app.canTakeBack(key) && !writing ? [{ label: t("compose.takeBack"), icon: "undo" as const, run: () => app.takeBack(key) }] : []),
		{ label: t("compose.continue"), icon: "next", separated: true, disabled: writing, run: () => (timeline.lastReply ? timeline.act("continue") : void send("")) },
		{ label: t("compose.regenerate"), icon: "refresh", disabled: writing || !timeline.lastReply, run: () => timeline.act("regenerate") },
		...more,
		...(scripts.length ? [{ label: t("library.user_script"), icon: "code" as const, separated: true, disabled: writing || runner.running, items: scripts.map(s => ({ label: s.name, run: () => void runner.run(s.code) })) }] : []),
		...(pickMany ? [{ label: t("story.pickMany"), icon: "checks" as const, separated: true, disabled: writing || !timeline.events.length, run: pickMany }] : []),
		{ label: t("story.addCastMore"), icon: "characters", separated: true, run: () => (adding = true) },
		about,
	]);
	function onkeydown(e: KeyboardEvent) {
		if (suggesting.onkeydown(e)) return;
		// Enter also finishes a Korean syllable, and on a phone it is the only way to a new line.
		if (e.key !== "Enter" || e.shiftKey || e.isComposing || window.matchMedia("(pointer: coarse)").matches) return;
		e.preventDefault();
		void submit();
	}
</script>

<div class="composer">
	{#if !choice}
		<div class="missing sc-edge" data-region="composer"><p>{t("story.noProvider")}</p><Button look="primary" onclick={() => app.router.go({ page: "settings", tab: "providers", item: "new" })}>{t("providers.add")}</Button><Menu label={t("story.add")} items={actions?.items() ?? []} /></div>
	{:else}
		{#if suggesting.options.length}<div class="commands"><SlashMenu options={suggesting.options} at={suggesting.at} onpick={complete} /></div>{/if}
		<form
			class="sc-edge"
			data-region="composer"
			{@attach drop("image/*", attach, { over: "[data-region=main]" })}
			onsubmit={e => {
				e.preventDefault();
				void submit();
			}}
		>
			{#if pictures.length}
				<ul>
					{#each pictures as sha, i (sha)}
						<li><Picture sha256={sha} storyId={story.id} channel="scene" /><button type="button" class="sc-press" aria-label={t("compose.removePicture")} onclick={() => setPictures(pictures.filter((_, at) => at !== i))}><Icon name="close" small /></button></li>
					{/each}
				</ul>
			{/if}
			<textarea
				bind:this={field}
				value={text}
				readonly={timeline.draft !== null}
				rows="1"
				aria-label={t("story.input")}
				placeholder={timeline.draft === null ? hint : t("compose.drafting")}
				{onkeydown}
				oninput={e => setText(e.currentTarget.value)}
				onpaste={e => {
					const files = [...(e.clipboardData?.files ?? [])];
					if (!files.length) return;
					e.preventDefault();
					void attach(files);
				}}
			></textarea>
			<div class="tools">
				<Menu icon="plus" label={t("story.add")} {items} />
				{#if cast.length > 1 && app.telling(story.id).view === "characters"}
					<span class="whom"><Select label={t("story.target")} value={target ?? ""} options={[{ value: "", label: t("story.everyone") }, ...cast.map(p => ({ value: p.id, label: p.name }))]} onchange={id => (target = id || null)} /></span>
				{/if}
				{#if buttons.length}<span class="quick"><QuickReplies {buttons} disabled={writing || runner.running} onpress={press} /></span>{/if}
				<span class="go" class:writing={writing || runner.running}>
					{#if runner.running}
						<IconButton icon="stop" label={t("slash.stop")} onclick={runner.stop} />
					{:else if writing}
						<IconButton icon="stop" label={t("story.stop")} onclick={timeline.stop} />
					{:else}
						<!-- The keyboard stays open for the next line. -->
						<IconButton icon="send" label={t(text.trim() || pictures.length ? "story.send" : "story.continue")} type="submit" onpointerdown={e => document.activeElement === field && e.preventDefault()} />
					{/if}
				</span>
			</div>
		</form>
	{/if}
</div>
<StoryActions bind:this={actions} {story} />
{#if asking}<TranslationDialog onclose={() => (asking = false)} ondone={translate} />{/if}
{#if adding}<AddCastDialog {story} onclose={() => (adding = false)} />{/if}

<style>
	.composer {
		position: relative;
		z-index: var(--layer-content);
		flex-shrink: 0;
		width: 100%;
		max-width: calc(var(--width-story) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-10) var(--space-page) var(--space-16);
	}
	/* Over the words of the story, which stay where they are. */
	.commands {
		position: absolute;
		inset: auto var(--space-page) 100%;
	}
	form,
	.missing {
		--edge-shadow: var(--shadow-composer);
		border-radius: var(--radius-card);
	}
	form {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto auto;
		align-items: end;
		gap: var(--space-4);
		padding: var(--space-8);
	}
	form:focus-within:has(textarea:focus-visible) {
		--edge: var(--color-focus);
	}
	.missing {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
		padding: var(--space-12) var(--space-16);
		color: var(--color-text-soft);
	}
	ul {
		display: flex;
		flex-wrap: wrap;
		grid-column: 1 / -1;
		gap: var(--space-8);
		margin: 0;
		padding: 0 0 var(--space-4);
		list-style: none;
	}
	li {
		position: relative;
		width: var(--size-app);
		height: var(--size-app);
		overflow: hidden;
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	li :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	li button {
		--press-rest: var(--color-popover);
		position: absolute;
		top: 0;
		right: 0;
		display: grid;
		place-items: center;
		width: var(--height-control-small);
		height: var(--height-control-small);
		border-radius: var(--radius-small);
	}
	textarea {
		display: block;
		grid-row: 2;
		grid-column: 2;
		width: 100%;
		max-height: var(--height-composer-max);
		padding: calc((var(--height-control) - var(--line-20)) / 2) var(--space-4);
		outline: 0;
		color: var(--color-text);
		resize: none;
		field-sizing: content;
	}
	.tools {
		display: contents;
	}
	.tools > :global(:first-child) {
		grid-row: 2;
		grid-column: 1;
	}
	.quick,
	.go {
		display: inline-flex;
		grid-row: 2;
		grid-column: 3;
	}
	.go {
		grid-column: 4;
	}
	.go :global(button) {
		--press-rest: var(--color-accent);
		--press-ink: var(--color-on-accent);
	}
	.writing :global(button) {
		--press-rest: var(--color-selected);
		--press-ink: var(--color-on-selected);
	}
	.whom {
		grid-row: 3;
		grid-column: 1 / -1;
	}
	.whom :global(select) {
		min-width: 0;
		min-height: var(--height-control-small);
		background-color: transparent;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
