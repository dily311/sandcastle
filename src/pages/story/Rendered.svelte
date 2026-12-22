<script lang="ts">
	import type { CardNodeV1 as Node, PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import Frame from "$/ui/Frame.svelte";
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
			<div class="box {toneOf(props.tone)}">{@render draw(children)}</div>
		{:else if kind === "row"}
			<div class="row" class:center={props.align === "center"} class:end={props.align === "end"}>{@render draw(children)}</div>
		{:else if kind === "text"}
			<span class="words" class:bold={"bold" in props && props.bold !== "false"} class:italic={"italic" in props && props.italic !== "false"} class:muted={"muted" in props && props.muted !== "false"} class:small={props.size === "small"} class:large={props.size === "large"} class:center={props.align === "center"} class:end={props.align === "end"}>{text}{@render draw(children)}</span>
		{:else if kind === "image"}
			{@const sha = pictureOf(props.label)}
			{#if sha}<div class="picture"><Picture sha256={sha} /></div>{:else if props.alt}<span class="words muted">{props.alt}</span>{/if}
		{:else if kind === "badge"}
			{#if text}<span class="badge {toneOf(props.tone)}">{text}</span>{/if}
		{:else if kind === "bar"}
			<div class="bar {toneOf(props.tone)}"><span>{props.label}</span><span>{props.value} / {props.max || 100}</span><progress max="100" value={share(props)} aria-label={props.label}></progress></div>
		{:else if kind === "divider"}
			<hr />
		{:else if kind === "speech"}
			{@const speaker = app.person(props.personId)}
			{@const mood = moodOf(speaker, props.mood)}
			<div class="speech">
				{#if speaker}<Face person={mood ? { ...speaker, metaJson: JSON.stringify({ assets: { avatarBlobSha256: mood } }) } : speaker} size="2.25rem" />{/if}
				<div><b>{props.name}{#if props.mood}<small>{props.mood}</small>{/if}</b>{@render draw(children)}</div>
			</div>
		{:else if kind === "choice" && (onchoose || chosen === null || chosen === text)}
			<button type="button" class="choice" class:chosen={chosen === text} disabled={!onchoose} onclick={() => onchoose?.(text)}>{#if children.length}{@render draw(children)}{:else}{text}{/if}</button>
		{/if}
	{/each}
{/snippet}

<div class="rendered">{@render draw(nodes)}</div>

<style>
	.rendered {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.box {
		--tone: var(--bg-active);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		box-shadow: inset 0.1875rem 0 0 var(--tone);
	}
	.speech {
		display: flex;
		gap: var(--space-3);
	}
	.speech > div {
		flex: 1;
		min-width: 0;
	}
	.speech b {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	.speech small {
		color: var(--text-secondary);
		font-weight: var(--fw-regular);
	}
	.gray {
		--tone: var(--bg-active);
	}
	.green {
		--tone: var(--green);
	}
	.blue {
		--tone: var(--blue);
	}
	.purple {
		--tone: var(--purple);
	}
	.yellow {
		--tone: var(--yellow);
	}
	.red {
		--tone: var(--red);
	}
	.box.paper {
		background: var(--accent-soft);
		box-shadow: none;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.row.center {
		justify-content: center;
	}
	.row.end {
		justify-content: flex-end;
	}
	.words {
		display: block;
		font-family: var(--font-story);
	}
	.words.center {
		text-align: center;
	}
	.words.end {
		text-align: right;
	}
	.bold {
		font-weight: var(--fw-bold);
	}
	.italic {
		font-style: italic;
	}
	.muted {
		color: var(--text-secondary);
	}
	.small {
		font-size: var(--fs-caption);
	}
	.large {
		font-size: var(--fs-subsection-heading);
	}
	.badge {
		padding: 0.0625rem 0.5rem;
		border-radius: 0.375rem;
		background: color-mix(in srgb, var(--tone, var(--bg-active)) 35%, var(--bg-main));
		font-size: var(--fs-caption);
	}
	.bar {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: 0.25rem var(--space-2);
		font-size: var(--fs-secondary);
	}
	progress {
		grid-column: 1 / -1;
		width: 100%;
		height: 0.5rem;
		overflow: hidden;
		border: 0;
		border-radius: 0.25rem;
		appearance: none;
		background: var(--bg-active);
	}
	progress::-webkit-progress-bar {
		background: var(--bg-active);
	}
	progress::-webkit-progress-value {
		background: var(--tone, var(--accent));
	}
	.bar.gray {
		--tone: var(--accent);
	}
	.picture :global(img) {
		max-width: min(100%, 16rem);
		border-radius: var(--radius-sm);
	}
	.phone-card {
		display: flex;
		align-items: flex-start;
		gap: var(--space-3);
		min-width: 9rem;
		padding: var(--space-1) 0;
	}
	.phone-card > div,
	.phone-card span {
		display: flex;
		flex-direction: column;
	}
	.phone-card small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.phone-card .answers {
		flex-flow: row wrap;
		gap: var(--space-1);
		margin-top: var(--space-2);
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
		background: var(--bg-active);
	}
	.choice {
		padding: var(--space-3) var(--space-4);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-family: var(--font-story);
		font-size: var(--fs-secondary);
		text-align: left;
	}
	.choice:hover:enabled {
		background: var(--accent-soft);
	}
	.choice:disabled {
		color: var(--text-secondary);
	}
	.chosen:disabled {
		background: var(--accent-soft);
		color: var(--text-primary);
	}
</style>
