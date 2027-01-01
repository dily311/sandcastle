<script lang="ts" module>
	export interface CardText {
		text: string;
		/** Story time. */
		at: number;
	}
</script>

<script lang="ts">
	import { displayDate } from "$/ui/time";
	import { drop } from "$/app/drop";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { pick, saveFile } from "$/app/files";
	import { dressed, themes } from "$/app/appearance.svelte";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Select from "$/ui/Select.svelte";
	import Slider from "$/ui/Slider.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { aligns, colorsOf, designs, drawCard, fonts, mask, pngOf, ratios, type Align, type CardFont, type Design, type Ratio } from "./card";

	/** Turns words of a story into a picture to keep or share. */
	let { story, card, pictures = [], onclose }: { story: Story; card: CardText; pictures?: string[]; onclose: () => void } = $props();
	const app = useApp();
	const KEY = "sandcastle.card";
	const first = { ratio: "1:1" as Ratio, design: "none" as Design, look: "", ground: "", text: "", accent: "", font: "story" as CardFont, align: "left" as Align, size: null as number | null, line: null as number | null, shade: true, title: true, time: false, hidden: "", replaced: "" };
	function saved(): typeof first {
		try {
			return { ...first, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
		} catch {
			return { ...first };
		}
	}
	/** The next card starts out looking the same. */
	const looks = $state(saved());
	$effect(() => localStorage.setItem(KEY, JSON.stringify(looks)));

	const schemes = themes().flatMap(theme => {
		const worn = [...new Set((["light", "dark"] as const).map(mode => dressed(theme.id, mode)))];
		return worn.map((value, i) => ({ value, label: worn.length > 1 ? `${theme.name} · ${t(i ? "settings.mode.dark" : "settings.mode.light")}` : theme.name }));
	});
	const { dataset } = document.documentElement;
	const scheme = $derived(schemes.find(s => s.value === looks.look) ?? schemes.find(s => s.value === dataset.theme) ?? schemes[0]);
	const base = $derived(colorsOf(scheme.value));
	const parts = ["ground", "text", "accent"] as const;

	let background = $state<string | null>(null);
	let choosingPicture = $state(false);
	const offered = $derived([...new Set([...pictures, ...[story.personaId, ...app.castOf(story.id)].flatMap(id => app.person(id) ?? []).flatMap(p => {
		const { avatar, background: own, expressions } = assetsOf(p);
		return [avatar, own, ...expressions.map(e => e.blobSha256)].filter(x => x !== null);
	})])]);
	let own = $state<string[]>([]);

	/** A narrow screen shows one part at a time, so that the preview stays in sight. */
	const tabs = ["look", "font", "words"] as const;
	let tab = $state<(typeof tabs)[number]>("look");
	const on = (part: (typeof tabs)[number]) => !app.layout.narrow || tab === part;

	let canvas: HTMLCanvasElement | null = null;
	let shown = $state("");
	let turn = 0;
	$effect(() => {
		const time = displayDate(card.at, language(), { dateStyle: "long", timeStyle: "short" });
		const input = {
			text: mask(card.text, looks.hidden, looks.replaced),
			title: looks.title ? story.title : "",
			caption: looks.time ? time : "",
			ratio: looks.ratio,
			design: looks.design,
			colors: { ...base, ground: looks.ground || base.ground, text: looks.text || base.text, accent: looks.accent || base.accent },
			font: looks.font,
			align: looks.align,
			size: looks.size,
			line: looks.line,
			shade: looks.shade,
		};
		void paint(input, background);
	});
	async function paint(input: Omit<Parameters<typeof drawCard>[0], "picture">, sha: string | null) {
		const mine = ++turn;
		try {
			const drawn = await drawCard({ ...input, picture: sha ? await load(sha) : null });
			if (mine !== turn) return;
			canvas = drawn;
			shown = drawn.toDataURL("image/png");
		} catch (error) {
			if (mine === turn) showError(t("card.failed"), error);
		}
	}
	async function load(sha: string): Promise<HTMLImageElement | null> {
		const lease = app.pictures.acquire(sha);
		try {
			const url = await lease.url;
			if (!url) return null;
			const image = new Image();
			image.src = url;
			await image.decode();
			return image;
		} finally {
			lease.release();
		}
	}
	async function upload(given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		const sha = file && (await app.savePicture(file));
		if (!sha) return;
		own = [sha, ...own];
		background = sha;
		choosingPicture = false;
	}
	async function copy() {
		if (!canvas) return;
		try {
			await navigator.clipboard.write([new ClipboardItem({ "image/png": pngOf(canvas) })]);
			showInfo(t("entry.copied"));
		} catch (error) {
			showError(t("error.copy"), error);
		}
	}
	async function save() {
		if (!canvas) return;
		try {
			await saveFile(`card-${new Date().toISOString().slice(0, 19).replace(/[-:T]/g, "")}.png`, await pngOf(canvas));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
	/** The color field knows only #rrggbb. */
	const plain = (color: string) => (/^#[0-9a-f]{6}$/i.test(color) ? color : "#888888");
</script>

<Dialog title={t("entry.card")} wide {onclose}>
	<div class="card" {@attach drop("image/*", upload, { over: "dialog", one: true })}>
		<div class="preview">{#if shown}<img src={shown} alt={t("card.preview")} />{/if}</div>
		<div class="options">
			{#if app.layout.narrow}<RadioGroup label={t("card.tabs")} value={tab} options={tabs.map(value => ({ value, label: t(`card.tab.${value}`) }))} onchange={next => (tab = next)} />{/if}
			{#if on("look")}
			<div class="field"><span>{t("card.picture")}</span>
				<div class="row">
					<Button aria-label={t("card.choosePicture")} aria-expanded={choosingPicture} onclick={() => (choosingPicture = !choosingPicture)}>
						{#if background}<span class="chosen-picture"><Picture sha256={background} thumbnail /></span>{:else}<Icon name="image" small />{/if}
						{t("card.choosePicture")}
					</Button>
					<Button onclick={() => upload()}><Icon name="plus" small />{t("card.upload")}</Button>
				</div>
				{#if choosingPicture}
					<div class="pictures" role="radiogroup" aria-label={t("card.picture")}>
						<button type="button" role="radio" aria-checked={background === null} aria-label={t("side.none")} title={t("side.none")} onclick={() => (background = null, choosingPicture = false)}><Icon name="close" small /></button>
						{#each [...new Set([...own, ...offered])] as sha, i (sha)}
							<button type="button" role="radio" aria-checked={background === sha} aria-label={t("card.pictureNo", { count: String(i + 1) })} onclick={() => (background = sha, choosingPicture = false)}><Picture sha256={sha} thumbnail lazy /></button>
						{/each}
					</div>
				{/if}
			</div>
			{#if background}<div class="row"><span aria-hidden="true">{t("card.shade")}</span><Switch label={t("card.shade")} checked={looks.shade} onchange={on => (looks.shade = on)} /></div>{/if}
			<div class="row"><span>{t("card.ratio")}</span><RadioGroup label={t("card.ratio")} value={looks.ratio} options={(Object.keys(ratios) as Ratio[]).map(r => ({ value: r, label: r }))} onchange={r => (looks.ratio = r)} /></div>
			<div class="row"><span aria-hidden="true">{t("card.design")}</span><Select label={t("card.design")} value={looks.design} options={designs.map(d => ({ value: d, label: t(`card.design.${d}`) }))} onchange={d => (looks.design = d)} /></div>
			<div class="row"><span aria-hidden="true">{t("card.colors")}</span><Select label={t("card.colors")} value={scheme.value} options={schemes} onchange={look => Object.assign(looks, { look, ground: "", text: "", accent: "" })} /></div>
			<div class="row"><span>{t("card.ownColors")}</span>
				<div class="swatches">
					{#each parts as part (part)}<label title={t(`card.color.${part}`)}><input type="color" aria-label={t(`card.color.${part}`)} value={plain(looks[part] || base[part])} oninput={e => (looks[part] = e.currentTarget.value)} />{t(`card.color.${part}`)}</label>{/each}
				</div>
			</div>
			{/if}
			{#if on("font")}
			<div class="row"><span>{t("card.align")}</span><RadioGroup label={t("card.align")} value={looks.align} options={aligns.map(a => ({ value: a, label: t(`card.align.${a}`) }))} onchange={a => (looks.align = a)} /></div>
			<div class="row"><span>{t("look.font")}</span><RadioGroup label={t("look.font")} value={looks.font} options={fonts.map(f => ({ value: f, label: t(`card.font.${f}`) }))} onchange={f => (looks.font = f)} /></div>
			<Slider label={t("card.size")} bind:value={looks.size} min={24} max={72} step={2} rest={44} unset={t("card.fit")} />
			<Slider label={t("look.line")} bind:value={looks.line} min={1.1} max={2.6} step={0.1} rest={1.6} unset={t("look.normal")} />
			{/if}
			{#if on("words")}
			<div class="row"><span aria-hidden="true">{t("card.title")}</span><Switch label={t("card.title")} checked={looks.title} onchange={on => (looks.title = on)} /></div>
			<div class="row"><span aria-hidden="true">{t("card.time")}</span><Switch label={t("card.time")} checked={looks.time} onchange={on => (looks.time = on)} /></div>
			<TextField label={t("card.hidden")} placeholder={t("lore.keysPlaceholder")} bind:value={looks.hidden} />
			<TextField label={t("card.replaced")} placeholder={t("card.replacedPlaceholder")} bind:value={looks.replaced} />
			{/if}
		</div>
	</div>
	<div class="actions"><Button onclick={copy}><Icon name="copy" small />{t("entry.copy")}</Button><Button look="primary" onclick={save}><Icon name="download" small />{t("common.save")}</Button></div>
</Dialog>

<style>
	.card {
		display: grid;
		grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr);
		gap: var(--space-20);
		height: min(65vh, 40rem);
	}
	.preview {
		display: grid;
		grid-template-rows: minmax(0, 1fr);
		place-items: center;
		min-height: 0;
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.preview img {
		max-width: 100%;
		max-height: 100%;
		border-radius: var(--radius-small);
		object-fit: contain;
	}
	.options {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		min-width: 0;
		padding-right: var(--space-4);
		overflow-y: auto;
	}
	.field,
	.row {
		font: var(--text-body);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-4) var(--space-12);
	}
	.pictures {
		display: flex;
		gap: var(--space-8);
		margin-top: var(--space-4);
		padding: 2px;
		overflow-x: auto;
	}
	.pictures button {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		width: 2.75rem;
		height: 2.75rem;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-card);
	}
	.pictures button[aria-checked="true"] {
		outline: var(--stroke-thick) solid var(--color-text);
	}
	.chosen-picture {
		display: block;
		width: var(--height-control);
		height: var(--height-control);
		overflow: hidden;
		border-radius: var(--radius-small);
	}
	.chosen-picture :global(img),
	.pictures :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.swatches {
		display: flex;
		gap: var(--space-12);
	}
	.swatches label {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		font: var(--text-caption);
	}
	input[type="color"] {
		width: 1.75rem;
		height: var(--height-pill);
		padding: 0;
		border: 0;
		border-radius: var(--radius-small);
		background: none;
		cursor: pointer;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
	@media (max-width: 900px) {
		.card {
			grid-template-columns: minmax(0, 1fr);
			height: auto;
		}
		.preview {
			height: 34vh;
		}
		.options {
			overflow: visible;
		}
	}
</style>
