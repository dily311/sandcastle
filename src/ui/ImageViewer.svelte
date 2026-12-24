<script lang="ts">
	import { saveFile } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Icon from "./Icon.svelte";
	import IconButton from "./IconButton.svelte";
	import { showError } from "./notices.svelte";
	import { opened } from "./overlays";
	import { rem } from "./screen";
	import { viewer } from "./viewing.svelte";

	const app = useApp();
	const LARGEST = 5;
	const NEAR = 2.5;
	const view = $derived(viewer.view!);
	const current = $derived(view.list[view.at]);
	const many = $derived(view.list.length > 1);
	let dialog = $state<HTMLDialogElement>();
	let stage = $state<HTMLElement>();
	let scale = $state(1);
	let x = $state(0);
	let y = $state(0);
	let moving = $state(false);
	$effect(() => {
		void current;
		scale = 1;
		x = y = 0;
	});

	function open(element: HTMLDialogElement) {
		const before = document.activeElement as HTMLElement | null;
		element.showModal();
		element.focus();
		const forget = opened(() => element.close());
		return () => {
			forget();
			before?.focus?.({ preventScroll: true });
		};
	}
	/** Keeps the point under the finger where it is. */
	function zoom(to: number, clientX: number, clientY: number) {
		const next = Math.min(LARGEST, Math.max(1, to));
		const box = stage!.getBoundingClientRect();
		const [px, py] = [clientX - box.left - box.width / 2, clientY - box.top - box.height / 2];
		x = next === 1 ? 0 : px - ((px - x) * next) / scale;
		y = next === 1 ? 0 : py - ((py - y) * next) / scale;
		scale = next;
	}
	const fingers = new Map<number, { x: number; y: number }>();
	let start = { x: 0, y: 0, atX: 0, atY: 0, apart: 0, scale: 1 };
	const apart = () => {
		const [a, b] = [...fingers.values()];
		return Math.hypot(a.x - b.x, a.y - b.y);
	};
	function begin() {
		const [first] = fingers.values();
		if (first) start = { x: first.x, y: first.y, atX: x, atY: y, apart: fingers.size > 1 ? apart() : 0, scale };
	}
	function onpointerdown(e: PointerEvent) {
		if ((e.target as Element).closest("button")) return;
		stage?.setPointerCapture?.(e.pointerId);
		fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
		moving = true;
		begin();
	}
	function onpointermove(e: PointerEvent) {
		if (!fingers.has(e.pointerId)) return;
		fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
		if (fingers.size > 1) {
			const [a, b] = [...fingers.values()];
			return zoom((start.scale * apart()) / start.apart, (a.x + b.x) / 2, (a.y + b.y) / 2);
		}
		const [dx, dy] = [e.clientX - start.x, e.clientY - start.y];
		if (scale > 1) [x, y] = [start.atX + dx, start.atY + dy];
		// Not zoomed in: sideways goes to the next one, down lets go.
		else [x, y] = Math.abs(dx) > Math.abs(dy) ? [many ? dx : 0, 0] : [0, Math.max(0, dy)];
	}
	function onpointerup(e: PointerEvent) {
		if (!fingers.delete(e.pointerId)) return;
		if (fingers.size) return begin();
		moving = false;
		if (scale > 1) return;
		if (y >= 5 * rem()) return dialog?.close();
		const sideways = x;
		x = y = 0;
		if (many && Math.abs(sideways) >= 3 * rem()) viewer.step(sideways < 0 ? 1 : -1);
	}
	async function save() {
		try {
			const blob = await app.pictures.read(current.sha256);
			await saveFile(`${current.name.replace(/[\\/:*?"<>|]/g, " ").trim() || current.sha256.slice(0, 12)}.${blob.type.split("/")[1]?.split("+")[0] ?? "img"}`, blob);
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
		if (step && many) viewer.step(step);
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} {@attach open} tabindex="-1" aria-label={t("viewer.label")} onclose={viewer.close} {onkeydown}>
	<header>
		<b>{current.name}</b>
		{#if many}<span>{view.at + 1} / {view.list.length}</span>{/if}
		<IconButton icon="download" label={t("common.save")} onclick={save} />
		<IconButton icon="close" label={t("viewer.close")} onclick={() => dialog?.close()} />
	</header>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div
		class="stage"
		class:moving
		bind:this={stage}
		{onpointerdown}
		{onpointermove}
		{onpointerup}
		onpointercancel={onpointerup}
		ondblclick={e => zoom(scale > 1 ? 1 : NEAR, e.clientX, e.clientY)}
		onwheel={e => (e.preventDefault(), zoom(scale * Math.exp(-e.deltaY / 400), e.clientX, e.clientY))}
	>
		{#key current.sha256}
			{#await app.pictures.url(current.sha256) then url}
				{#if url}<img src={url} alt={current.name} draggable="false" style:transform="translate({x}px, {y}px) scale({scale})" />{:else}<p>{t("story.noPicture")}</p>{/if}
			{/await}
		{/key}
		{#if many}
			<span class="step before"><IconButton icon="back" label={t("pictures.previous")} onclick={() => viewer.step(-1)} /></span>
			<span class="step after"><IconButton icon="forward" label={t("pictures.next")} onclick={() => viewer.step(1)} /></span>
		{/if}
	</div>
	{#if view.onpick || current.actions?.length}
		<footer>
			{#each current.actions ?? [] as action (action.label)}<Button small disabled={action.disabled} onclick={action.run}><Icon name={action.icon} small />{action.label}</Button>{/each}
			{#if view.onpick}<Button look="primary" onclick={() => view.onpick!(current)}>{t("viewer.pick")}</Button>{/if}
		</footer>
	{/if}
</dialog>

<style>
	dialog {
		inset: 0;
		width: 100%;
		max-width: none;
		height: 100%;
		max-height: none;
		margin: 0;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
		overflow: hidden;
		border: 0;
		outline: 0;
		background: var(--viewer-bg);
		color: var(--viewer-text);
		--text-primary: var(--viewer-text);
		--text-secondary: var(--viewer-text);
		--bg-hover: var(--viewer-control);
		--bg-active: var(--viewer-control);
		--button: var(--viewer-control);
		--focus-ring: var(--viewer-text);
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
	}
	header {
		z-index: 1;
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: var(--topbar-height);
		padding: 0 var(--space-3) 0 var(--space-5);
		font-size: var(--fs-secondary);
	}
	b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font-weight: var(--fw-control);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	header span {
		font-variant-numeric: tabular-nums;
	}
	.stage {
		position: relative;
		display: grid;
		flex: 1;
		place-items: center;
		min-height: 0;
		cursor: zoom-in;
		touch-action: none;
	}
	img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: contain;
		transition: transform var(--motion-fast);
		user-select: none;
	}
	.moving {
		cursor: grabbing;
	}
	.moving img {
		transition: none;
	}
	.step {
		position: absolute;
		z-index: 1;
		top: calc(50% - var(--control-height) / 2);
		border-radius: var(--radius-item);
		background: var(--viewer-control);
	}
	.before {
		left: var(--space-4);
	}
	.after {
		right: var(--space-4);
	}
	footer {
		z-index: 1;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-4) var(--space-4);
	}
	@media (max-width: 900px) {
		.step {
			display: none;
		}
	}
</style>
