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
	import { chosenOf, isPage, pageOf, partsOf, stickersOf, toneOf, type Transfer } from "./rendered";

	/** The parts of an entry: text, story cards, and choices. What the model wrote never becomes a style or an address. */
	let { nodes, actorId = null, answer = null, onchoose = null, money = null }: { nodes: Node[]; actorId?: string | null; answer?: string | null; onchoose?: ((text: string) => void) | null; money?: { outcome: (transfer: Transfer) => Transfer["status"]; reply?: (transfer: Transfer, status: "accepted" | "returned") => void } | null } = $props();
	const app = useApp();
	/** Once one was taken, the others are gone. */
	const chosen = $derived(onchoose ? null : chosenOf(nodes, answer));
	const pictureOf = (label: string | undefined) => {
		const person = app.person(actorId);
		return person && assetsOf(person).expressions.find(e => e.label.toLowerCase() === label?.toLowerCase())?.blobSha256;
	};
	/** The picture of someone in this mood, when there is one. */
	const moodOf = (person: Person | undefined, mood: string | undefined) => person && mood && assetsOf(person).expressions.find(e => e.label.toLowerCase() === mood.toLowerCase())?.blobSha256;
	const stickerOf = ({ pack, label }: { pack: string; label: string }) => app.library.all("sticker_pack").filter(p => p.name === pack).flatMap(stickersOf).find(s => s.label === label)?.blobSha256;
	const share = (props: Node["props"]) => {
		const [value, max] = [Number(props.value), Number(props.max || 100)];
		return max > 0 ? Math.min(100, Math.max(0, (value / max) * 100)) : 0;
	};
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
			<div class="box {tone}" data-part="card" data-tone={tone}>{@render draw(children)}</div>
		{:else if kind === "row"}
			<div class="row" data-part="card-row" class:center={props.align === "center"} class:end={props.align === "end"}>{@render draw(children)}</div>
		{:else if kind === "text"}
			<span class="words" data-part="card-text" class:bold={"bold" in props && props.bold !== "false"} class:italic={"italic" in props && props.italic !== "false"} class:muted={"muted" in props && props.muted !== "false"} class:small={props.size === "small"} class:large={props.size === "large"} class:center={props.align === "center"} class:end={props.align === "end"}>{text}{@render draw(children)}</span>
		{:else if kind === "image"}
			{@const sha = pictureOf(props.label)}
			{#if sha}<div class="picture" data-part="card-image"><Picture sha256={sha} /></div>{:else if props.alt}<span class="words muted" data-part="card-image">{props.alt}</span>{/if}
		{:else if kind === "badge"}
			{#if text}
				{@const tone = toneOf(props.tone)}
				<span class="badge {tone}" data-part="card-badge" data-tone={tone}>{text}</span>
			{/if}
		{:else if kind === "bar"}
			{@const tone = toneOf(props.tone)}
			<div class="bar {tone}" data-part="card-bar" data-tone={tone}><span>{props.label}</span><span>{props.value} / {props.max || 100}</span><progress data-part="card-progress" max="100" value={share(props)} aria-label={props.label}></progress></div>
		{:else if kind === "divider"}
			<hr data-part="card-divider" />
		{:else if kind === "speech"}
			{@const speaker = app.person(props.personId)}
			{@const mood = moodOf(speaker, props.mood)}
			<div class="speech" data-part="dialogue" style:--character="var(--color-{hueOf(props.personId)}-text)">
				{#if speaker}<Face person={mood ? { ...speaker, metaJson: JSON.stringify({ assets: { avatarBlobSha256: mood } }) } : speaker} size="2.25rem" />{/if}
				<div><b>{props.name}{#if props.mood}<small>{props.mood}</small>{/if}</b>{@render draw(children)}</div>
			</div>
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
		--tone: var(--color-selected);
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-card);
		background: var(--color-sunken);
		box-shadow: inset 0.1875rem 0 0 var(--tone);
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
	.gray {
		--tone: var(--color-selected);
	}
	.green {
		--tone: var(--color-green-fill);
	}
	.blue {
		--tone: var(--color-blue-fill);
	}
	.purple {
		--tone: var(--color-purple-fill);
	}
	.yellow {
		--tone: var(--color-yellow-fill);
	}
	.red {
		--tone: var(--color-red-fill);
	}
	.box.paper {
		background: var(--color-accent-soft);
		box-shadow: none;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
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
		background: color-mix(in srgb, var(--tone, var(--color-scope-global)) 35%, var(--color-main));
		font: var(--text-caption);
	}
	.bar {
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
	.bar.gray {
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
		--press-rest: var(--color-accent-soft);
		opacity: 1;
	}
</style>
