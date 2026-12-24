<script lang="ts" module>
	export interface CardText {
		text: string;
		/** Story time. */
		at: number;
	}
</script>

<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { choosePicture } from "$/app/choosing.svelte";
	import { saveFile } from "$/app/files";
	import { themes } from "$/app/appearance.svelte";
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
	import Tabs from "$/ui/Tabs.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { aligns, colorsOf, designs, drawCard, fonts, mask, pngOf, ratios, type Align, type CardFont, type Design, type Ratio } from "./card";

	/** Turns words of a story into a picture to keep or share. */
	let { story, card, pictures = [], onclose }: { story: Story; card: CardText; pictures?: string[]; onclose: () => void } = $props();
	const app = useApp();
	const KEY = "sandcastle.card";
	const first = { ratio: "1:1" as Ratio, design: "none" as Design, look: "", ground: "", text: "", accent: "", font: "story" as CardFont, align: "left" as Align, size: null as number | null, line: null as number | null, gap: null as number | null, shadow: false, shade: true, title: true, time: false, hidden: "", replaced: "" };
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

	const schemes = themes().flatMap(theme => (["light", "dark"] as const).map(mode => ({ value: `${theme.id} ${mode}`, label: `${theme.name} · ${t(`settings.mode.${mode}`)}`, theme: theme.id, mode })));
	const { dataset } = document.documentElement;
	const scheme = $derived(schemes.find(s => s.value === looks.look) ?? schemes.find(s => s.theme === dataset.theme && s.mode === dataset.mode) ?? schemes[0]);
	const base = $derived(colorsOf(scheme.theme, scheme.mode));
	const parts = ["ground", "text", "accent"] as const;

	let background = $state<string | null>(null);
	const offered = $derived([...new Set([...pictures, ...[story.personaId, ...app.castOf(story.id)].flatMap(id => app.person(id) ?? []).flatMap(p => {
		const { avatar, background: own, expressions } = assetsOf(p);
		return [avatar, own, ...expressions.map(e => e.blobSha256)].filter(x => x !== null);
	})])]);
	let own = $state<string[]>([]);

	const tabs = ["ground", "look", "font", "words"] as const;
	let tab = $state<(typeof tabs)[number]>("ground");
	const id = $props.id();

	let canvas: HTMLCanvasElement | null = null;
	let shown = $state("");
	let turn = 0;
	$effect(() => {
		const time = new Date(card.at).toLocaleString(language(), { dateStyle: "long", timeStyle: "short" });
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
			gap: looks.gap,
			shadow: looks.shadow,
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
		const url = await app.pictures.url(sha);
		if (!url) return null;
		const image = new Image();
		image.src = url;
		await image.decode();
		return image;
	}
	async function upload() {
		const sha = await choosePicture(background);
		if (!sha) return;
		if (!offered.includes(sha)) own = [sha, ...own.filter(one => one !== sha)];
		background = sha;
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

<Dialog title={t("entry.card")} size="xl" tall {onclose}>
	<div class="card">
		<div class="preview">{#if shown}<img src={shown} alt={t("card.preview")} />{/if}</div>
		<div class="side">
			<div class="tabs"><Tabs label={t("card.tabs")} value={tab} options={tabs.map(value => ({ value, label: t(`card.tab.${value}`) }))} controls="{id}-panel" onchange={next => (tab = next)} /></div>
			<div class="options" role="tabpanel" id="{id}-panel" aria-label={t(`card.tab.${tab}`)}>
				{#if tab === "ground"}
					<div class="pictures" role="radiogroup" aria-label={t("card.picture")}>
						<button type="button" aria-label={t("picker.title")} title={t("picker.title")} onclick={upload}><Icon name="plus" small /></button>
						<button type="button" role="radio" aria-checked={background === null} aria-label={t("side.none")} title={t("side.none")} onclick={() => (background = null)}><Icon name="none" small /></button>
						{#each [...own, ...offered] as sha, i (sha)}
							<button type="button" role="radio" aria-checked={background === sha} aria-label={t("card.pictureNo", { count: String(i + 1) })} onclick={() => (background = sha)}><Picture sha256={sha} small /></button>
						{/each}
					</div>
					{#if background}<div class="row"><span aria-hidden="true">{t("card.shade")}</span><Switch label={t("card.shade")} checked={looks.shade} onchange={on => (looks.shade = on)} /></div>{/if}
					<div class="row"><span>{t("card.ratio")}</span><RadioGroup label={t("card.ratio")} value={looks.ratio} options={(Object.keys(ratios) as Ratio[]).map(r => ({ value: r, label: r }))} onchange={r => (looks.ratio = r)} /></div>
				{:else if tab === "look"}
					<div class="row"><span aria-hidden="true">{t("card.design")}</span><Select fill label={t("card.design")} value={looks.design} options={designs.map(d => ({ value: d, label: t(`card.design.${d}`) }))} onchange={d => (looks.design = d)} /></div>
					<div class="row"><span aria-hidden="true">{t("card.colors")}</span><Select fill label={t("card.colors")} value={scheme.value} options={schemes} onchange={look => Object.assign(looks, { look, ground: "", text: "", accent: "" })} /></div>
					<div class="row"><span>{t("card.ownColors")}</span>
				<div class="swatches">
					{#each parts as part (part)}<label title={t(`card.color.${part}`)}><input type="color" aria-label={t(`card.color.${part}`)} value={plain(looks[part] || base[part])} oninput={e => (looks[part] = e.currentTarget.value)} />{t(`card.color.${part}`)}</label>{/each}
				</div>
			</div>
				{:else if tab === "font"}
					<div class="row"><span>{t("look.font")}</span><RadioGroup label={t("look.font")} value={looks.font} options={fonts.map(f => ({ value: f, label: t(`card.font.${f}`) }))} onchange={f => (looks.font = f)} /></div>
					<div class="row"><span>{t("card.align")}</span><RadioGroup label={t("card.align")} value={looks.align} options={aligns.map(a => ({ value: a, label: t(`card.align.${a}`) }))} onchange={a => (looks.align = a)} /></div>
					<Slider label={t("card.size")} bind:value={looks.size} min={24} max={72} step={2} rest={44} unset={t("card.fit")} />
					<Slider label={t("look.line")} bind:value={looks.line} min={1.1} max={2.6} step={0.1} rest={1.6} unset={t("look.normal")} />
					<Slider label={t("card.gap")} bind:value={looks.gap} min={0} max={3} step={0.1} rest={0.8} unset={t("look.normal")} />
					<div class="row"><span aria-hidden="true">{t("card.shadow")}</span><Switch label={t("card.shadow")} checked={looks.shadow} onchange={on => (looks.shadow = on)} /></div>
				{:else}
					<div class="row"><span aria-hidden="true">{t("card.title")}</span><Switch label={t("card.title")} checked={looks.title} onchange={on => (looks.title = on)} /></div>
					<div class="row"><span aria-hidden="true">{t("card.time")}</span><Switch label={t("card.time")} checked={looks.time} onchange={on => (looks.time = on)} /></div>
					<TextField label={t("card.hidden")} placeholder={t("lore.keysPlaceholder")} bind:value={looks.hidden} />
					<TextField label={t("card.replaced")} placeholder={t("card.replacedPlaceholder")} bind:value={looks.replaced} />
				{/if}
			</div>
			<div class="actions"><Button onclick={copy}><Icon name="copy" small />{t("entry.copy")}</Button><Button look="primary" onclick={save}><Icon name="download" small />{t("common.save")}</Button></div>
		</div>
	</div>
</Dialog>

<style>
	.card {
		display: grid;
		flex: 1;
		grid-template-columns: minmax(0, 1fr) 23.25rem;
		gap: var(--space-6);
		min-height: 0;
	}
	:global(dialog:has(.card)) {
		--dialog-height: 43.75rem;
	}
	.preview {
		display: grid;
		grid-template-rows: minmax(0, 1fr);
		place-items: center;
		min-height: 0;
	}
	.preview img {
		max-width: 100%;
		max-height: 100%;
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
		object-fit: contain;
	}
	.side {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
		min-height: 0;
	}
	.tabs > :global(div) {
		display: grid;
		grid-auto-columns: 1fr;
		grid-auto-flow: column;
	}
	.options {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-35);
		min-height: 0;
		overflow-y: auto;
	}
	.row {
		display: grid;
		grid-template-columns: 4rem minmax(0, 1fr);
		align-items: center;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	.row > :global(label) {
		justify-self: end;
	}
	.row:has(> :global(label:only-of-type)) {
		grid-template-columns: 1fr auto;
	}
	.pictures {
		display: flex;
		gap: var(--space-2);
		flex-shrink: 0;
		padding: var(--space-1);
		overflow-x: auto;
		touch-action: pan-x;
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
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	.pictures button[aria-checked="true"] {
		outline: 2px solid var(--text-primary);
		outline-offset: 1px;
	}
	.pictures :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.swatches {
		display: flex;
		gap: var(--space-3);
	}
	.swatches label {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		font-size: var(--fs-caption);
	}
	input[type="color"] {
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		cursor: pointer;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
	.actions > :global(button) {
		min-width: 6.5rem;
		min-height: var(--control-height-lg);
	}
	@media (max-width: 900px) {
		.card {
			grid-template-rows: 42% minmax(0, 1fr);
			grid-template-columns: minmax(0, 1fr);
			gap: var(--space-3);
		}
		.actions > :global(button) {
			flex: 1;
		}
	}
</style>
