<script lang="ts">
	// 상태창 스티커 (사용자 요청, 띄운 창·채팅방 위 줄을 대신함): 상태창마다 스티커 하나 — 끌어서 아무 데나 옮기고,
	// 누르면 상태창 카드가 스티커 옆에 펼쳐지고 다시 누르면 접힌다. 데스크톱·Android 똑같이.
	// 자리·펼침·카드 크기·모양은 캐릭터마다 상태창마다 이 기기에 저장 (statusView)
	import { _ } from "$lib/utils/i18n";
	import { layout } from "$app/layout.svelte";
	import type { Block } from "$features/character/format";
	import StatusWindow from "./StatusWindow.svelte";
	import StickerEditDialog from "./StickerEditDialog.svelte";
	import StickerFace from "./StickerFace.svelte";
	import { STICKER_SIZE, cardBox, clampStickerPos, defaultStickerPos, stickerGroups, stickerId, stickerLabel, type Pos } from "./sticker";
	import { statusView } from "./statusView.svelte";

	interface Props {
		blocks: Block[];
		selected: ReadonlySet<string>;
		/** 스티커 주인 (캐릭터 id): 같은 상태창이라도 캐릭터마다 따로 */
		ownerId: string;
		/** 정규식 출처(status:<id>) → 정규식 이름 */
		names?: Record<string, string>;
	}
	let { blocks, selected, ownerId, names = {} }: Props = $props();

	/** 이만큼 움직이면 누른 게 아니라 끈 것 */
	const DRAG_SLOP = 6;
	const CARD_W = 320;
	const MIN_W = 220;
	const MIN_H = 80;

	let vw = $state(typeof window !== "undefined" ? window.innerWidth : 1280);
	let vh = $state(typeof window !== "undefined" ? window.innerHeight : 800);

	const stickers = $derived(
		stickerGroups(blocks, selected).map((g, index) => ({
			...g,
			index,
			id: stickerId(ownerId, g.key),
			label: stickerLabel(g.key, names, { status: $_("statusUi.winSingle"), template: $_("statusUi.templateName") }),
		})),
	);
	type Sticker = (typeof stickers)[number];

	/** 끄는 동안의 자리 (놓으면 저장) */
	let live = $state<Record<string, Pos>>({});
	function posOf(s: Sticker): Pos {
		return clampStickerPos(live[s.id] ?? statusView.pos(s.id) ?? defaultStickerPos(s.index, vw, vh), vw, vh);
	}

	// ---- 끌기·누르기 ----
	let drag: { id: string; px: number; py: number; x: number; y: number; moved: boolean } | null = null;
	/** 마지막으로 만진 것을 맨 앞에 */
	let front = $state("");
	function down(e: PointerEvent, s: Sticker) {
		if (e.button !== 0) return;
		suppressClick = "";
		const p = posOf(s);
		drag = { id: s.id, px: e.clientX, py: e.clientY, x: p.x, y: p.y, moved: false };
		front = s.id;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
	}
	function move(e: PointerEvent, s: Sticker) {
		if (!drag || drag.id !== s.id) return;
		const dx = e.clientX - drag.px;
		const dy = e.clientY - drag.py;
		if (!drag.moved && Math.hypot(dx, dy) < DRAG_SLOP) return;
		drag.moved = true;
		live[s.id] = clampStickerPos({ x: drag.x + dx, y: drag.y + dy }, vw, vh);
	}
	/** 끌었으면 자리를 저장하고 이번 누름(click)은 무시 */
	let suppressClick = "";
	/** 방금 붙인 스티커 (붙는 효과가 끝나면 풀린다) */
	let stuck = $state("");
	function up(s: Sticker) {
		if (!drag || drag.id !== s.id) return;
		if (drag.moved && live[s.id]) {
			statusView.setPos(s.id, live[s.id]);
			suppressClick = s.id;
			// 같은 스티커를 연달아 붙여도 효과가 다시 돌도록 한 틱 비운다
			stuck = "";
			requestAnimationFrame(() => (stuck = s.id));
		}
		delete live[s.id];
		drag = null;
	}
	function click(s: Sticker) {
		if (suppressClick === s.id) {
			suppressClick = "";
			return;
		}
		front = s.id;
		statusView.setOpen(s.id, !statusView.isOpen(s.id));
	}
	/** 방향키로도 옮긴다 (Shift는 크게) */
	function key(e: KeyboardEvent, s: Sticker) {
		const d = e.shiftKey ? 32 : 8;
		const step: Record<string, [number, number]> = { ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] };
		const st = step[e.key];
		if (!st) return;
		e.preventDefault();
		const p = posOf(s);
		statusView.setPos(s.id, clampStickerPos({ x: p.x + st[0], y: p.y + st[1] }, vw, vh));
	}

	// ---- 펼친 카드 크기 (데스크톱: CSS resize 모서리) ----
	function trackResize(node: HTMLDivElement, id: string) {
		let cur = id;
		let t: ReturnType<typeof setTimeout> | undefined;
		let first = true;
		const ro = new ResizeObserver(() => {
			// 처음 그릴 때 한 번은 저장하지 않는다 (사용자가 바꾼 것만)
			if (first) {
				first = false;
				return;
			}
			if (layout.narrow) return;
			const w = Math.max(MIN_W, Math.round(node.offsetWidth));
			const h = Math.max(MIN_H, Math.round(node.offsetHeight));
			clearTimeout(t);
			t = setTimeout(() => statusView.setSize(cur, { w, h }), 300);
		});
		ro.observe(node);
		return {
			update(next: string) {
				cur = next;
			},
			destroy() {
				ro.disconnect();
				clearTimeout(t);
			},
		};
	}

	let editing = $state<Sticker | null>(null);

	function onresize() {
		vw = window.innerWidth;
		vh = window.innerHeight;
	}
</script>

<svelte:window {onresize} />

{#each stickers as s (s.id)}
	{@const p = posOf(s)}
	{@const open = statusView.isOpen(s.id)}
	{@const size = statusView.size(s.id)}
	{@const box = cardBox(p, layout.narrow ? 360 : (size?.w ?? CARD_W), vw, vh)}
	<button
		type="button"
		class="sticker sc-status-sticker"
		class:open
		class:front={front === s.id}
		class:dragging={!!live[s.id]}
		class:stuck={stuck === s.id}
		style:left="{p.x}px"
		style:top="{p.y}px"
		style:width="{STICKER_SIZE}px"
		style:height="{STICKER_SIZE}px"
		aria-expanded={open}
		aria-label={$_(open ? "statusUi.stickerCollapseAria" : "statusUi.stickerExpandAria", { values: { name: s.label } })}
		title={s.label}
		onpointerdown={(e) => down(e, s)}
		onpointermove={(e) => move(e, s)}
		onpointerup={() => up(s)}
		onpointercancel={() => up(s)}
		onclick={() => click(s)}
		onkeydown={(e) => key(e, s)}
		onanimationend={(e) => {
			if (e.target === e.currentTarget && stuck === s.id) stuck = "";
		}}
	>
		<StickerFace look={statusView.look(s.id)} size={STICKER_SIZE} />
	</button>
	{#if open}
		<div
			use:trackResize={s.id}
			class="card sc-status-sticker-card"
			class:front={front === s.id}
			class:resizable={!layout.narrow}
			role="dialog"
			tabindex="-1"
			aria-label={s.label}
			style:left="{box.x}px"
			style:top={box.top === null ? null : `${box.top}px`}
			style:bottom={box.bottom === null ? null : `${box.bottom}px`}
			style:width="{box.w}px"
			style:height={!layout.narrow && size ? `${Math.min(size.h, box.maxH)}px` : null}
			style:max-height="{box.maxH}px"
			onpointerdown={() => (front = s.id)}
		>
			<div class="body"><StatusWindow blocks={s.blocks} bare /></div>
		</div>
	{/if}
{/each}

{#if editing}
	<StickerEditDialog open id={editing.id} label={editing.label} onclose={() => (editing = null)} />
{/if}

<style>
	.sticker {
		position: fixed;
		z-index: var(--z-popover);
		display: grid;
		place-items: center;
		padding: 0;
		border: none;
		border-radius: var(--radius-md);
		background: none;
		cursor: grab;
		touch-action: none;
		user-select: none;
		-webkit-user-select: none;
		-webkit-touch-callout: none;
		--rest: rotate(-6deg);
		transform: var(--rest);
		filter: drop-shadow(0 1px 1px rgb(0 0 0 / 0.25));
		transition:
			transform var(--duration-fast) var(--ease),
			filter var(--duration-fast) var(--ease);
	}
	.sticker:hover {
		transform: rotate(-2deg) scale(1.06);
	}
	/* 누르는 순간 종이 끝이 살짝 들리는 느낌 */
	.sticker:active:not(.dragging) {
		transform: rotate(-1deg) scale(1.1);
		filter: drop-shadow(0 3px 3px rgb(0 0 0 / 0.3));
	}
	.sticker.open {
		--rest: rotate(0deg) scale(1.08);
		transform: var(--rest);
	}
	/* 떼어 든 상태: 크게 기울고 그림자가 깊어진다 */
	.sticker.dragging {
		cursor: grabbing;
		transform: rotate(4deg) scale(1.16);
		filter: drop-shadow(0 10px 8px rgb(0 0 0 / 0.35));
		transition: none;
	}
	/* 붙이는 순간: 꾹 눌려 납작해졌다가 튀어 오르며 제자리에 앉고, 둘레로 물결이 번진다 */
	.sticker.stuck {
		animation: stick 360ms cubic-bezier(0.3, 1.5, 0.5, 1);
	}
	.sticker.stuck::after {
		content: "";
		position: absolute;
		inset: 4px;
		border-radius: var(--radius-md);
		border: 2px solid var(--accent);
		pointer-events: none;
		animation: ripple 460ms ease-out forwards;
	}
	.sticker:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.sticker.front {
		z-index: calc(var(--z-popover) + 2);
	}
	.card {
		position: fixed;
		z-index: var(--z-popover);
		display: flex;
		flex-direction: column;
		min-height: 40px;
		overflow: hidden;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		box-shadow: var(--shadow-lg);
		animation: pop var(--duration-fast) var(--ease);
	}
	.card.resizable {
		min-width: 220px;
		resize: both;
	}
	.card.front {
		z-index: calc(var(--z-popover) + 1);
	}
	.body {
		flex: 1;
		overflow: auto;
		padding: var(--space-2);
	}
	@keyframes stick {
		0% {
			transform: rotate(4deg) scale(1.16);
			filter: drop-shadow(0 10px 8px rgb(0 0 0 / 0.35));
		}
		30% {
			transform: rotate(0deg) scale(0.88, 0.8);
			filter: drop-shadow(0 0 0 rgb(0 0 0 / 0.3));
		}
		65% {
			transform: rotate(-3deg) scale(1.06, 1.1);
		}
		100% {
			transform: var(--rest);
			filter: drop-shadow(0 1px 1px rgb(0 0 0 / 0.25));
		}
	}
	@keyframes ripple {
		from {
			opacity: 0.7;
			transform: scale(0.8);
		}
		to {
			opacity: 0;
			transform: scale(1.7);
		}
	}
	@keyframes pop {
		from {
			opacity: 0;
			transform: scale(0.96);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.sticker,
		.card {
			transition: none;
			animation: none;
		}
		.sticker.stuck,
		.sticker.stuck::after {
			animation: none;
		}
		.sticker.stuck::after {
			display: none;
		}
	}
</style>
