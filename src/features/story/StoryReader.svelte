<script lang="ts">
	import { onDestroy, untrack } from "svelte";
	import { ChevronDown, GitBranch, Smartphone } from "@lucide/svelte";
	import type { Line } from "./types";
	import { anchorIn, getReadPos, scrollToPos, setReadPos, type ReadPos } from "../character/readPos";

	let { lines, branchId, reading, onphone, onfork }: {
		lines: Line[];
		branchId: string;
		reading: boolean;
		onphone: (id: string) => void;
		onfork: (id: string) => void;
	} = $props();

	// 장면은 하나씩, 이어진 연락은 한 덩어리. 쓰기 화면은 장면만 (연락 흔적 없음)
	const blocks = $derived.by(() => {
		const groups: Line[][] = [];
		for (const line of lines) {
			const last = groups.at(-1);
			if (last && line.channel !== "scene" && last[0].channel !== "scene") last.push(line);
			else groups.push([line]);
		}
		return groups;
	});
	const shown = $derived(reading ? blocks : blocks.filter((b) => b[0].channel === "scene"));
	// 날짜·장소 구분은 장면끼리만 비교 (연락이 끼어도 흔적이 남지 않게)
	const breaks = $derived.by(() => {
		const ids = new Set<string>();
		let prev: Line | undefined;
		for (const l of lines) {
			if (l.channel !== "scene") continue;
			if (prev?.day !== l.day || prev?.place !== l.place) ids.add(l.id);
			prev = l;
		}
		return ids;
	});
	const kind =(l: Line) => (l.channel === "call" ? "통화" : l.channel === "group" ? "단톡" : "문자");

	let scroller: HTMLElement;
	let expanded = $state<Record<string, boolean>>({});
	let active = "";
	let shownReading: boolean | null = null;
	let carry: ReadPos | null = null;
	let pending: ReadPos | null = null;
	let saveTimer: ReturnType<typeof setTimeout>;
	let follow = true;
	let previousCount = 0;

	function save() {
		clearTimeout(saveTimer);
		if (!active || !scroller) return;
		const anchor = pending ?? anchorIn(scroller);
		if (anchor) setReadPos(active, anchor);
		pending = null;
	}
	function scheduleSave() {
		clearTimeout(saveTimer);
		follow = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= 48;
		pending = anchorIn(scroller);
		saveTimer = setTimeout(save, 150);
	}
	/** 저장된 자리를 지금 보이는 칸으로. 접힌 연락은 열지 않고 알약 자리로, 쓰기 화면에선 가장 가까운 장면으로 */
	function restore(pos: ReadPos): boolean {
		if (scrollToPos(scroller, pos)) return true;
		const i = lines.findIndex((l) => l.id === pos.messageId);
		if (i < 0) return false;
		if (reading) {
			const run = blocks.find((b) => b.includes(lines[i]));
			return !!run && scrollToPos(scroller, { messageId: run[0].id, ratio: 0 });
		}
		const before = lines.slice(0, i).reverse().find((l) => l.channel === "scene");
		const after = lines.slice(i).find((l) => l.channel === "scene");
		if (before) return scrollToPos(scroller, { messageId: before.id, ratio: 1 });
		return !!after && scrollToPos(scroller, { messageId: after.id, ratio: 0 });
	}

	onDestroy(save);
	$effect.pre(() => {
		const branch = branchId;
		const mode = reading;
		untrack(() => {
			if (active !== branch) {
				save();
				expanded = {};
			} else if (scroller && mode !== shownReading) {
				clearTimeout(saveTimer);
				pending = null;
				carry = anchorIn(scroller);
				if (!mode) expanded = {};
				if (carry) setReadPos(active, carry);
			}
		});
	});
	$effect(() => {
		const count = shown.length;
		const branch = branchId;
		const mode = reading;
		if (!scroller) return;
		untrack(() => {
			if (active !== branch) {
				active = branch;
				shownReading = mode;
				const saved = getReadPos(active);
				scroller.scrollTop = 0;
				if (!saved || !restore(saved)) scroller.scrollTop = scroller.scrollHeight;
			} else if (mode !== shownReading) {
				shownReading = mode;
				if (carry) {
					scroller.scrollTop = 0;
					restore(carry);
				}
				carry = null;
			} else if (count > previousCount && follow && !mode) {
				scroller.scrollTop = scroller.scrollHeight;
			}
			follow = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= 48;
			previousCount = count;
		});
	});
</script>

<svelte:window onpagehide={save} />

<section class="story-reader sc-chat-scroll" aria-label="이야기 본문" bind:this={scroller} onscroll={scheduleSave}>
	<article class="text sc-chat-log">
		{#each shown as block (block[0].id)}
			{@const first = block[0]}
			{#if breaks.has(first.id)}
				<div class="break"><span>{first.day}일째</span> · <span>{first.place}</span></div>
			{/if}
			{#if first.channel === "scene"}
				<section id="msg-{first.id}" class="scene">
					{#each first.text.trim().split(/\n{2,}/) as paragraph}<p>{paragraph}</p>{/each}
					<button class="fork" onclick={() => onfork(first.id)} title="여기서 분기" aria-label="여기서 분기"><GitBranch size={14} /></button>
				</section>
			{:else}
				{@const open = !!expanded[first.id]}
				<aside class="contact" id={open ? undefined : "msg-" + first.id} data-count={block.length}>
					<button class="pill" aria-expanded={open} onclick={() => (expanded[first.id] = !open)}>
						<Smartphone size={13} /> 연락 {block.length}건 <ChevronDown size={13} />
					</button>
					{#if open}
						<ol>
							{#each block as item (item.id)}
								<li id="msg-{item.id}">
									<span class="who">{item.author} · {kind(item)}</span>
									<span class="said">{item.text}</span>
									<button class="to-phone" aria-label="폰에서 보기" title="폰에서 보기" onclick={() => onphone(item.id)}><Smartphone size={13} /></button>
								</li>
							{/each}
						</ol>
					{/if}
				</aside>
			{/if}
		{/each}
	</article>
</section>

<style>
	.story-reader { height: 100%; min-height: 0; overflow: auto; overscroll-behavior: contain; background: var(--surface); color: var(--text); }
	.text { display: flex; flex-direction: column; gap: var(--space-2); max-width: var(--page-reading); margin: 0 auto; padding: var(--space-6) var(--space-6) var(--space-10); font-size: 15.5px; line-height: 1.85; overflow-wrap: anywhere; }
	.break { margin: var(--space-4) 0 var(--space-2); text-align: center; font-size: 12.5px; letter-spacing: 0.05em; color: var(--text-faint); }
	.scene { position: relative; word-break: keep-all; }
	p { margin: 0 0 0.9em; white-space: pre-wrap; }
	button { display: inline-flex; align-items: center; gap: 0.35rem; border: 0; background: none; color: var(--text-faint); cursor: pointer; font: inherit; }
	.fork { position: absolute; top: 0.2rem; inset-inline-end: calc(-1 * var(--space-6)); padding: 4px; border-radius: 6px; opacity: 0; transition: opacity 0.15s; }
	.scene:hover .fork, .fork:focus-visible { opacity: 0.6; }
	@media (hover: none) { .fork { opacity: 0.3; } }
	.contact { display: flex; flex-direction: column; align-items: center; margin: var(--space-2) 0; }
	.pill { position: relative; min-height: 28px; padding: 0.1rem 0.75rem; border: 1px solid var(--border); border-radius: 999px; font-size: 12.5px; color: var(--text-muted); }
	.pill:hover, .pill:focus-visible { color: var(--text); background: var(--surface-hover); }
	@media (pointer: coarse) { .pill::after { content: ""; position: absolute; inset: -8px 0; } }
	.pill[aria-expanded="true"] :global(svg:last-child) { transform: rotate(180deg); }
	ol { align-self: stretch; margin: var(--space-2) 0 0; padding: 0 0 0 var(--space-4); list-style: none; border-inline-start: 2px solid var(--border); font-size: 14px; line-height: 1.7; color: var(--text-muted); }
	li { display: flex; align-items: baseline; gap: 0.5rem; }
	.who { flex: none; font-size: 12.5px; color: var(--text-faint); }
	.said { flex: 1; min-width: 0; white-space: pre-wrap; }
	.to-phone { flex: none; align-self: center; padding: 4px; border-radius: 6px; opacity: 0.6; }
	.to-phone:hover, .to-phone:focus-visible { opacity: 1; }
</style>
