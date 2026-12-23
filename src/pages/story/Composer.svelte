<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { isSlash, quickButtons, suggest, type Place, type QuickButton } from "$/app/slash/commands";
	import QuickReplyBar from "$/app/slash/QuickReplyBar.svelte";
	import { createRunner } from "$/app/slash/runner.svelte";
	import SlashMenu from "$/app/slash/SlashMenu.svelte";
	import AddCastDialog from "$/app/AddCastDialog.svelte";
	import { pick } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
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
		send: (text: string, attachments?: string[]) => Promise<boolean>;
		pickMany: () => void;
	}
	let { story, timeline, target = $bindable(), send, pickMany }: Props = $props();
	const app = useApp();
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const choice = $derived(app.generation(story.id));
	const writing = $derived(timeline.writing);
	/** What is typed. A draft shows here while it is written, and cannot be typed over. */
	const text = $derived(timeline.draft ?? app.unsent.get(story.id));
	const setText = (next: string) => app.unsent.set(story.id, next);
	const MOST = 4;
	const pictures = $derived(app.unsent.pictures(story.id));
	const setPictures = (next: string[]) => app.unsent.attach(story.id, next);
	let asking = $state(false);
	const media = $derived(app.settings?.media);
	let adding = $state(false);
	let field = $state<HTMLTextAreaElement>();

	const place = $derived<Place>({ app, storyId: story.id, channel: "scene", timeline, input: { get: () => app.unsent.get(story.id), set: setText } });
	const runner = createRunner(() => place);
	const suggestions = $derived(timeline.draft === null ? suggest(text, "scene") : []);
	let at = $state(0);
	$effect(() => {
		void suggestions.length;
		at = 0;
	});
	const complete = (name: string) => (setText(`/${name} `), field?.focus());
	const HIDDEN = "sandcastle.quickHidden";
	let quickHidden = $state(localStorage.getItem(HIDDEN) === "1");
	const buttons = $derived(quickButtons(app, story.id));
	function press({ message, send: now }: QuickButton) {
		if (isSlash(message)) return void runner.run(message);
		if (now) return void send(message);
		setText(text.trim() ? `${text}\n${message}` : message);
		field?.focus();
	}

	async function submit() {
		if (writing || runner.running) return;
		if (isSlash(text) && !pictures.length) {
			const script = text;
			setText("");
			return runner.run(script);
		}
		const [sent, shown] = [text, pictures];
		setText("");
		setPictures([]);
		// A picture alone still needs words to stand beside in the story.
		if (await send(sent.trim() || (shown.length ? t("story.showsPicture") : ""), shown)) return;
		if (!app.unsent.get(story.id)) setText(sent);
		if (!pictures.length) setPictures(shown);
	}
	async function attach(files: File[]) {
		for (const file of files.filter(f => f.type.startsWith("image/")).slice(0, MOST - pictures.length)) {
			const sha = await app.savePicture(file);
			if (sha) setPictures([...pictures, sha]);
		}
	}
	async function translate() {
		if (!media?.translation.enabled) return void (asking = true);
		try {
			const [translated] = await app.commands.translateV1({ texts: [text], language: media.inputLanguage, refresh: false, storyId: story.id });
			app.write(story.id, translated);
		} catch (error) {
			showError(t("error.translate"), error);
		}
	}
	const items = $derived<MenuItem[]>([
		{ label: t("compose.picture"), icon: "image", disabled: pictures.length >= MOST, run: async () => attach(await pick("image/*", true)) },
		{ label: t("compose.ghostwrite"), icon: "edit", disabled: writing, run: () => timeline.act("ghostwrite", text.trim()) },
		{ label: t("compose.translate"), icon: "translate", disabled: writing || !text.trim(), run: translate },
		...(app.canTakeBack(story.id) && !writing ? [{ label: t("compose.takeBack"), icon: "undo" as const, run: () => app.takeBack(story.id) }] : []),
		{ label: t("compose.continue"), icon: "next", separated: true, disabled: writing, run: () => (timeline.lastReply ? timeline.act("continue") : void send("")) },
		{ label: t("compose.regenerate"), icon: "refresh", disabled: writing || !timeline.lastReply, run: () => timeline.act("regenerate") },
		...(buttons.length ? [{ label: t(quickHidden ? "quick.show" : "quick.hide"), icon: "bolt" as const, separated: true, run: () => localStorage.setItem(HIDDEN, (quickHidden = !quickHidden) ? "1" : "0") }] : []),
		{ label: t("story.pickMany"), icon: "checks", separated: true, disabled: writing || !timeline.events.length, run: pickMany },
		{ label: t("story.addCastMore"), icon: "characters", separated: true, run: () => (adding = true) },
	]);
	function onkeydown(e: KeyboardEvent) {
		if (suggestions.length && !e.isComposing) {
			const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
			if (step) {
				e.preventDefault();
				at = (at + step + suggestions.length) % suggestions.length;
				return;
			}
			// A command that is written in full is ready to go.
			const whole = suggestions.some(s => `/${s.name}` === text.trim());
			if (e.key === "Tab" || (e.key === "Enter" && !whole)) {
				e.preventDefault();
				return complete(suggestions[at].name);
			}
		}
		// Enter also finishes a Korean syllable, and on a phone it is the only way to a new line.
		if (e.key !== "Enter" || e.shiftKey || e.isComposing || window.matchMedia("(pointer: coarse)").matches) return;
		e.preventDefault();
		void submit();
	}
</script>

<div class="composer">
	{#if !choice}
		<div class="missing"><p>{t("story.noProvider")}</p><Button look="primary" onclick={() => app.router.go({ page: "settings", tab: "providers", item: "new" })}>{t("providers.add")}</Button></div>
	{:else}
		{#if suggestions.length}<SlashMenu options={suggestions} {at} onpick={complete} />{/if}
		{#if buttons.length && !quickHidden}<QuickReplyBar {buttons} disabled={writing || runner.running} onpress={press} />{/if}
		<form
			onsubmit={e => {
				e.preventDefault();
				void submit();
			}}
		>
			{#if pictures.length}
				<ul>
					{#each pictures as sha, i (sha)}
						<li><Picture sha256={sha} /><button type="button" aria-label={t("compose.removePicture")} onclick={() => setPictures(pictures.filter((_, at) => at !== i))}><Icon name="close" small /></button></li>
					{/each}
				</ul>
			{/if}
			<textarea
				bind:this={field}
				value={text}
				readonly={timeline.draft !== null}
				rows="1"
				aria-label={t("story.input")}
				placeholder={t(timeline.draft === null ? "story.input" : "compose.drafting")}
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
					<Select label={t("story.target")} value={target ?? ""} options={[{ value: "", label: t("story.everyone") }, ...cast.map(p => ({ value: p.id, label: p.name }))]} onchange={id => (target = id || null)} />
				{/if}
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
{#if asking}<TranslationDialog onclose={() => (asking = false)} ondone={translate} />{/if}
{#if adding}<AddCastDialog {story} onclose={() => (adding = false)} />{/if}

<style>
	.composer {
		flex-shrink: 0;
		width: 100%;
		max-width: calc(var(--narrative-max-width) + 2 * var(--space-5));
		margin: 0 auto;
		padding: 0 var(--space-5) var(--space-4);
	}
	form,
	.missing {
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	form {
		padding: var(--space-2);
	}
	form:focus-within {
		outline: 2px solid var(--bg-active);
	}
	.missing {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	ul {
		display: flex;
		gap: var(--space-2);
		margin: 0 0 var(--space-2);
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
		width: 4rem;
		height: 4rem;
		overflow: hidden;
		border-radius: var(--radius-sm);
		background: var(--bg-active);
	}
	li :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	li button {
		position: absolute;
		top: 0.125rem;
		right: 0.125rem;
		display: grid;
		place-items: center;
		width: 1.5rem;
		height: 1.5rem;
		padding: 0;
		border: 0;
		border-radius: 0.375rem;
		background: var(--bg-main);
	}
	textarea {
		display: block;
		width: 100%;
		max-height: 11rem;
		padding: var(--space-1) var(--space-2);
		border: 0;
		outline: 0;
		background: transparent;
		font-family: var(--font-story);
		line-height: 1.6;
		resize: none;
		field-sizing: content;
	}
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.go {
		display: inline-flex;
		margin-left: auto;
	}
	.go :global(button),
	.go :global(button:hover:enabled) {
		width: 2.5rem;
		height: 2.25rem;
		background: var(--accent);
		color: var(--accent-contrast);
	}
	.writing :global(button),
	.writing :global(button:hover:enabled) {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	.tools :global(select) {
		min-width: 0;
		background: transparent;
	}
	@media (max-width: 900px) {
		.composer {
			padding: 0 var(--space-3) var(--space-2);
		}
	}
</style>
