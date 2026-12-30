<script lang="ts">
	import type { CardNodeV1 as Node, PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import Frame from "$/ui/Frame.svelte";
	import { hueOf } from "$/ui/seed";
	import Icon from "$/ui/Icon.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { chosenOf, columnsOf, isPage, pageOf, partsOf, stickersOf, tableOf, toneOf, type Transfer } from "./rendered";

	/** The parts of an entry: text, story cards, and choices. What the model wrote never becomes a style or an address. */
	let { nodes, actorId = null, answer = null, onchoose = null, money = null }: { nodes: Node[]; actorId?: string | null; answer?: string | null; onchoose?: ((text: string) => void) | null; money?: { outcome: (transfer: Transfer) => Transfer["status"]; reply?: (transfer: Transfer, status: "accepted" | "returned") => void } | null } = $props();
	const app = useApp();
	/** Once one was taken, the others are gone. */
	const chosen = $derived(onchoose ? null : chosenOf(nodes, answer));
	const pictureOf = ({ personId, label }: Node["props"]) => {
		const person = app.person(personId ?? actorId);
		return person && assetsOf(person).expressions.find(e => e.label.toLowerCase() === label?.toLowerCase())?.blobSha256;
	};
	/** The picture of someone in this mood, when there is one. */
	const moodOf = (person: Person | undefined, mood: string | undefined) => person && mood && assetsOf(person).expressions.find(e => e.label.toLowerCase() === mood.toLowerCase())?.blobSha256;
	const stickerOf = ({ pack, label }: { pack: string; label: string }) => app.library.all("sticker_pack").filter(p => p.name === pack).flatMap(stickersOf).find(s => s.label === label)?.blobSha256;
	const share = (props: Node["props"]) => {
		const [value, max] = [Number(props.value), Number(props.max || 100)];
		return max > 0 ? Math.min(1, Math.max(0, value / max)) : 0;
	};
	const on = (props: Node["props"], name: string) => name in props && props[name] !== "false";
</script>

{#snippet draw(nodes: Node[])}
	{#each nodes as node, i (i)}
		{@const { kind, text, props, children } = node}
		{#if kind === "markdown"}
			{#if isPage(text)}<Frame html={pageOf(text)} title={t("entry.page")} />{:else}
				{#each partsOf(text) as part, p (p)}
					{#if part.words}<Markdown text={part.words} />
					{:else if part.sticker}
						{@const sha = stickerOf(part.sticker)}
						<div class="sticker">{#if sha}<Picture sha256={sha} />{:else}<span class="words muted">[{part.sticker.label}]</span>{/if}</div>
					{:else if part.transfer}
						{@const sent = part.transfer}
						{@const outcome = sent.status ? null : money?.outcome(sent)}
						<div class="phone-card">
							<Icon name="won" />
							<div>
								<b>{t("money.amount", { amount: sent.amount.toLocaleString(language()) })}</b>
								{#if sent.memo}<span>{sent.memo}</span>{/if}
								<small>{t(sent.status ? `money.${sent.status}` : outcome ? `money.was.${outcome}` : "money.sent")}</small>
								{#if money?.reply && !sent.status && !outcome}<span class="answers"><Button look="primary" onclick={() => money!.reply!(sent, "accepted")}>{t("money.accept")}</Button><Button onclick={() => money!.reply!(sent, "returned")}>{t("money.return")}</Button></span>{/if}
							</div>
						</div>
					{:else if part.call !== undefined}
						<div class="phone-card"><Icon name="call" /><div><b>{t("call.title")}</b><small>{part.call || t("call.missed")}</small></div></div>
					{/if}
				{/each}
			{/if}
		{:else if kind === "box"}
			{@const tone = toneOf(props.tone)}
			<div class="box {tone}" data-part="card" data-tone={tone}>{#if props.title}<b class="title" data-part="card-title">{props.title}</b>{/if}{@render draw(children)}</div>
		{:else if kind === "grid"}
			<div class="grid" data-part="card-grid" data-columns={columnsOf(props.columns)}>{@render draw(children)}</div>
		{:else if kind === "stack" && props.direction !== "row"}
			<div class="stack" data-part="card-stack" class:center={props.align === "center"} class:end={props.align === "end"} class:tight={props.gap === "small"} class:wide={props.gap === "large"}>{@render draw(children)}</div>
		{:else if kind === "row" || kind === "stack"}
			<div class="row" data-part="card-row" class:start={props.align === "start"} class:center={props.align === "center"} class:end={props.align === "end"}>{@render draw(children)}</div>
		{:else if kind === "text"}
			<span class="words" data-part="card-text" class:bold={on(props, "bold")} class:italic={on(props, "italic")} class:muted={on(props, "muted")} class:small={props.size === "small"} class:large={props.size === "large"} class:center={props.align === "center"} class:end={props.align === "end"}>{text}{@render draw(children)}</span>
		{:else if kind === "image"}
			{@const sha = pictureOf(props)}
			{#if sha}<figure class="picture" data-part="card-image"><Picture sha256={sha} />{#if props.caption}<figcaption data-part="card-caption">{props.caption}</figcaption>{/if}</figure>{:else if props.alt}<span class="words muted" data-part="card-image">{props.alt}</span>{/if}
		{:else if kind === "badge"}
			{@const word = text || children.map(one => one.text.trim()).join(" ")}
			{#if word}
				{@const tone = toneOf(props.tone)}
				<span class="badge {tone}" data-part="card-badge" data-tone={tone}>{word}</span>
			{/if}
		{:else if kind === "gauge"}
			{@const tone = toneOf(props.tone)}
			<div class="gauge {tone}" data-part="card-bar" data-tone={tone} style:--share={share(props)}><span data-part="card-bar-label">{props.label}</span><span data-part="card-bar-value">{props.value} / {props.max || 100}</span><progress data-part="card-progress" max="100" value={share(props) * 100} aria-label={props.label}></progress></div>
		{:else if kind === "stat"}
			{@const tone = toneOf(props.tone)}
			<div class="stat {tone}" data-part="card-stat" data-tone={tone}><span data-part="card-stat-label">{props.label}</span><b data-part="card-stat-value">{props.value}</b>{#if props.note}<small data-part="card-stat-note">{props.note}</small>{/if}</div>
		{:else if kind === "table"}
			{@const table = tableOf(children.filter(one => one.kind === "markdown").map(one => one.text).join("\n"))}
			{#if table}
				{#if table.rest}<Markdown text={table.rest} />{/if}
				<div class="table" data-part="card-table">
					<table>
						{#if props.title}<caption data-part="card-title">{props.title}</caption>{/if}
						{#if table.head}<thead><tr>{#each table.head as cell, c (c)}<th scope="col" data-align={table.align[c]}>{cell}</th>{/each}</tr></thead>{/if}
						<tbody>{#each table.rows as row, r (r)}<tr>{#each row as cell, c (c)}<td data-align={table.align[c]}><Markdown text={cell} /></td>{/each}</tr>{/each}</tbody>
					</table>
				</div>
			{:else}{@render draw(children.filter(one => one.kind === "markdown"))}{/if}
			{@render draw(children.filter(one => one.kind !== "markdown"))}
		{:else if kind === "fold"}
			<details data-part="card-fold" open={on(props, "open")}><summary data-part="card-title"><Icon name="forward" small /><span>{props.title || t("entry.unfold")}</span></summary><div class="stack">{@render draw(children)}</div></details>
		{:else if kind === "divider"}
			<hr data-part="card-divider" />
		{:else if kind === "speech"}
			{@const speaker = app.person(props.personId)}
			{@const mood = moodOf(speaker, props.mood)}
			<div class="speech" data-part="dialogue" style:--character="var(--color-{hueOf(props.personId)}-text)">
				{#if speaker}<Face person={mood ? { ...speaker, metaJson: JSON.stringify({ assets: { avatarBlobSha256: mood } }) } : speaker} size="2.25rem" />{/if}
				<div><b>{props.name}{#if props.mood}<small>{props.mood}</small>{/if}</b>{@render draw(children)}</div>
			</div>
		{:else if kind === "button"}
			<button type="button" class="button sc-press" data-part="card-button" disabled={!onchoose} onclick={() => onchoose?.(text)}>{@render draw(children)}</button>
		{:else if kind === "choice" && (onchoose || chosen === null || chosen === text)}
			<button type="button" class="choice sc-press sc-edge" data-part="card-choice" data-chosen={chosen === text ? "" : undefined} class:chosen={chosen === text} disabled={!onchoose} onclick={() => onchoose?.(text)}>{#if children.length}{@render draw(children)}{:else}{text}{/if}</button>
		{/if}
	{/each}
{/snippet}

<div class="rendered">{@render draw(nodes)}</div>

<style>
	.rendered {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.box {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-card);
		background: var(--color-sunken);
	}
	.speech {
		display: flex;
		gap: var(--space-12);
	}
	.speech > div {
		flex: 1;
		min-width: 0;
	}
	.speech b {
		color: var(--character);
		display: flex;
		align-items: baseline;
		gap: var(--space-8);
		font: var(--text-body-strong);
	}
	.speech small {
		color: var(--color-text-soft);
		font-weight: var(--weight-regular);
	}
	/* A tone is the colors that the theme has for it: a fill, and words on a soft ground. */
	.gray {
		--tone: var(--color-text-soft);
		--tone-ground: var(--color-main);
		--tone-ink: var(--color-text-soft);
	}
	.green {
		--tone: var(--color-green-fill);
		--tone-ground: var(--color-green-soft);
		--tone-ink: var(--color-green-text);
	}
	.blue {
		--tone: var(--color-blue-fill);
		--tone-ground: var(--color-blue-soft);
		--tone-ink: var(--color-blue-text);
	}
	.purple {
		--tone: var(--color-purple-fill);
		--tone-ground: var(--color-purple-soft);
		--tone-ink: var(--color-purple-text);
	}
	.yellow {
		--tone: var(--color-yellow-fill);
		--tone-ground: var(--color-yellow-soft);
		--tone-ink: var(--color-yellow-text);
	}
	.red {
		--tone: var(--color-red-fill);
		--tone-ground: var(--color-red-soft);
		--tone-ink: var(--color-red-text);
	}
	.box.paper {
		background: var(--color-card);
		box-shadow: inset 0 0 0 1px var(--color-line);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.stack {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		min-width: 0;
	}
	.stack.center {
		align-items: center;
		text-align: center;
	}
	.stack.end {
		align-items: flex-end;
		text-align: right;
	}
	.stack.tight {
		gap: var(--space-2);
	}
	.stack.wide {
		gap: var(--space-16);
	}
	.grid {
		display: grid;
		gap: var(--space-8) var(--space-12);
	}
	.grid > :global(*) {
		min-width: 0;
	}
	[data-columns="2"] {
		grid-template-columns: repeat(2, minmax(0, 1fr));
	}
	[data-columns="3"] {
		grid-template-columns: repeat(3, minmax(0, 1fr));
	}
	[data-columns="4"] {
		grid-template-columns: repeat(4, minmax(0, 1fr));
	}
	:global(:root[data-size="small"]) :is([data-columns="3"], [data-columns="4"]) {
		grid-template-columns: repeat(2, minmax(0, 1fr));
	}
	.title {
		font: var(--text-body-strong);
	}
	.stat {
		display: flex;
		flex-direction: column;
		padding: var(--space-8) var(--space-10);
		border-radius: var(--radius-control);
		background: var(--color-main);
		overflow-wrap: anywhere;
	}
	.stat > span,
	.stat > small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.stat > b {
		color: var(--tone-ink);
		font: var(--text-section);
	}
	/* Paper has a ground of its own, which the words of a tone were not chosen for. */
	.stat.gray > b,
	.paper .stat > b {
		color: var(--color-text);
	}
	.table {
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font: var(--text-body);
	}
	caption {
		padding-bottom: var(--space-6);
		font: var(--text-body-strong);
		text-align: start;
	}
	th,
	td {
		padding: var(--space-6) var(--space-8);
		border-bottom: 1px solid var(--color-line);
		text-align: start;
		vertical-align: top;
	}
	th {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	[data-align="center"] {
		text-align: center;
	}
	[data-align="end"] {
		text-align: end;
	}
	tbody tr:last-child td {
		border-bottom: 0;
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		min-height: var(--height-control);
		font: var(--text-body-medium);
		list-style: none;
		cursor: pointer;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	summary :global(.icon) {
		transition: rotate var(--motion-hover) var(--ease-in-out);
	}
	[open] > summary :global(.icon) {
		rotate: 90deg;
	}
	details > div {
		padding: var(--space-4) 0 var(--space-4) var(--space-20);
	}
	.button {
		--press-rest: var(--color-text);
		--press-ink: var(--color-main);
		align-self: flex-start;
		min-height: var(--height-control);
		padding: var(--space-4) var(--space-12);
		border-radius: var(--radius-control);
		font: var(--text-body-medium);
	}
	.button:disabled {
		opacity: var(--opacity-disabled);
	}
	.picture {
		margin: 0;
	}
	figcaption {
		margin-top: var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.row.start {
		justify-content: flex-start;
	}
	.row.center {
		justify-content: center;
	}
	.row.end {
		justify-content: flex-end;
	}
	.words {
		display: block;
		font: var(--text-story);
	}
	/* The words inside are Markdown, which has a font of its own. */
	:is(.words, .button, .table) :global(.text) {
		font: inherit;
	}
	.words.center {
		text-align: center;
	}
	.words.end {
		text-align: right;
	}
	.bold {
		font-weight: var(--weight-strong);
	}
	.italic {
		font-style: italic;
	}
	.muted {
		color: var(--color-text-soft);
	}
	.small {
		font: var(--text-caption);
	}
	.large {
		font: var(--text-section);
	}
	.badge {
		padding: 0.0625rem var(--space-8);
		border-radius: var(--radius-small);
		background: var(--tone-ground);
		color: var(--tone-ink);
		font: var(--text-caption);
	}
	.gauge {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: var(--space-4) var(--space-8);
		font: var(--text-body);
	}
	progress {
		grid-column: 1 / -1;
		width: 100%;
		height: 0.5rem;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-small);
		appearance: none;
		background: var(--color-line);
	}
	progress::-webkit-progress-bar {
		background: var(--color-line);
	}
	progress::-webkit-progress-value {
		background: var(--tone, var(--color-accent));
	}
	.gauge.gray {
		--tone: var(--color-accent);
	}
	.picture :global(img) {
		max-width: min(100%, 16rem);
		border-radius: var(--radius-control);
	}
	.phone-card {
		display: flex;
		align-items: flex-start;
		gap: var(--space-12);
		min-width: 9rem;
		padding: var(--space-4) 0;
	}
	.phone-card > div,
	.phone-card span {
		display: flex;
		flex-direction: column;
	}
	.phone-card small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.phone-card .answers {
		flex-flow: row wrap;
		gap: var(--space-4);
		margin-top: var(--space-8);
	}
	.sticker :global(img) {
		width: 6rem;
		height: 6rem;
		object-fit: contain;
	}
	hr {
		width: 100%;
		height: 1px;
		margin: 0;
		border: 0;
		background: var(--color-line);
	}
	.choice {
		--press-rest: var(--color-card);
		min-height: var(--height-button);
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
	}
	.chosen:disabled {
		--press-rest: var(--color-selected);
		--press-ink: var(--color-on-selected);
		opacity: 1;
	}
</style>
