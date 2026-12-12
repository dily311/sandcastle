<script lang="ts">
	// 공통 아바타 편집기 (M48-8, 5-E-17-3 맞추기를 넓힘): 앱 안 그림에서 고르기·파일 올리기·지우기 + 끌어서 위치, 휠·막대로 확대.
	// 원본 그림은 그대로 두고 위치·확대만 값으로 저장한다 (2026-12-09 기본 결정). 저장은 부르는 쪽이 (onsave)
	import { _ } from "svelte-i18n";
	import { Images, Trash2, Upload } from "@lucide/svelte";
	import type { AvatarFit } from "$ipc/bindings";
	import { fileSrc } from "$shared/ipc/file";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import Avatar from "./Avatar.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";
	import ImageLibraryDialog, { type PickerImageTab } from "./ImageLibraryDialog.svelte";

	interface Props {
		open: boolean;
		name: string;
		/** 지금 그림 경로 (파일 경로, fileSrc 전) */
		path: string | null;
		color?: string | null;
		fit: AvatarFit | null;
		/** 앱 그림 고르기 창의 추가 탭 (예: 캐릭터 에셋) */
		extraTabs?: PickerImageTab[];
		onclose: () => void;
		/** path가 바뀌었으면 새 경로(null = 지움), fit null = 가운데·확대 없음 */
		onsave: (r: { path: string | null; fit: AvatarFit | null }) => void | Promise<void>;
	}
	let { open, name, path, color = null, fit, extraTabs = [], onclose, onsave }: Props = $props();

	type Fit = { x: number; y: number; zoom: number };
	const SIZE = 200;
	const CENTER: Fit = { x: 50, y: 50, zoom: 1 };
	let cur = $state<Fit>({ ...CENTER });
	let draft = $state<string | null>(null);
	let library = $state(false);
	$effect(() => {
		if (!open) return;
		cur = { x: fit?.x ?? 50, y: fit?.y ?? 50, zoom: fit?.zoom ?? 1 };
		draft = path;
	});
	const src = $derived(fileSrc(draft) ?? null);

	const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
	const round = (v: number) => Math.round(v * 10) / 10;

	let drag = $state<{ px: number; py: number; x: number; y: number } | null>(null);
	function down(e: PointerEvent) {
		if (!draft) return;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		drag = { px: e.clientX, py: e.clientY, x: cur.x, y: cur.y };
	}
	function move(e: PointerEvent) {
		if (!drag) return;
		// 그림을 오른쪽으로 끌면 보이는 곳은 왼쪽으로
		const k = 100 / (SIZE * cur.zoom);
		cur = { ...cur, x: round(clamp(drag.x - (e.clientX - drag.px) * k, 0, 100)), y: round(clamp(drag.y - (e.clientY - drag.py) * k, 0, 100)) };
	}
	function up() {
		drag = null;
	}
	function wheel(e: WheelEvent) {
		if (!draft) return;
		e.preventDefault();
		cur = { ...cur, zoom: round(clamp(cur.zoom - e.deltaY * 0.002, 1, 4)) };
	}
	function key(e: KeyboardEvent) {
		const d = e.shiftKey ? 10 : 2;
		const step: Record<string, [number, number]> = { ArrowLeft: [d, 0], ArrowRight: [-d, 0], ArrowUp: [0, d], ArrowDown: [0, -d] };
		const s = step[e.key];
		if (!s) return;
		e.preventDefault();
		cur = { ...cur, x: clamp(cur.x + s[0], 0, 100), y: clamp(cur.y + s[1], 0, 100) };
	}
	/** 새 그림이면 위치·확대는 가운데로 */
	function use(p: string | null) {
		if (p === draft) return;
		draft = p;
		cur = { ...CENTER };
	}
	async function upload() {
		const [p] = await pickFiles([IMAGE_FILES], false);
		if (p) use(p);
		library = false;
	}
	const isCenter = $derived(cur.x === 50 && cur.y === 50 && cur.zoom === 1);
	let saving = $state(false);
	async function save() {
		saving = true;
		try {
			await onsave({ path: draft, fit: !draft || isCenter ? null : { ...cur } });
			onclose();
		} finally {
			saving = false;
		}
	}
</script>

<Dialog {open} title={$_("ui.avatarEditTitle")} size="sm" {onclose}>
	<div class="fit">
		<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (방향키로도 옮김) -->
		<div
			class="stage"
			class:dragging={!!drag}
			role="application"
			aria-label={$_("ui.avatarFitStageAria")}
			tabindex="0"
			onpointerdown={down}
			onpointermove={move}
			onpointerup={up}
			onpointercancel={up}
			onwheel={wheel}
			onkeydown={key}
		>
			<Avatar {name} {src} {color} size={SIZE} fit={cur} />
		</div>
		<div class="src-btns">
			<Button size="sm" variant="secondary" onclick={() => (library = true)}>{#snippet icon()}<Images />{/snippet}{$_("ui.avatarFromApp")}</Button>
			<Button size="sm" variant="secondary" onclick={upload}>{#snippet icon()}<Upload />{/snippet}{$_("ui.avatarUpload")}</Button>
			{#if draft}<Button size="sm" variant="ghost" onclick={() => use(null)}>{#snippet icon()}<Trash2 />{/snippet}{$_("ui.avatarRemove")}</Button>{/if}
		</div>
		{#if draft}
			<div class="zoom">
				<span class="faint" aria-hidden="true">1×</span>
				<input type="range" min="1" max="4" step="0.05" bind:value={cur.zoom} aria-label={$_("ui.avatarFitZoomAria")} />
				<span class="faint" aria-hidden="true">4×</span>
			</div>
			<div class="small">
				<Avatar {name} {src} {color} size={56} fit={cur} />
				<Avatar {name} {src} {color} size={36} fit={cur} />
				<Avatar {name} {src} {color} size={22} fit={cur} />
			</div>
		{/if}
	</div>
	{#snippet footer()}
		<Button variant="ghost" disabled={!draft || isCenter} onclick={() => (cur = { ...CENTER })}>{$_("ui.avatarFitCenter")}</Button>
		<span class="grow"></span>
		<Button variant="ghost" onclick={onclose}>{$_("common.cancel")}</Button>
		<Button variant="primary" loading={saving} onclick={save}>{$_("common.save")}</Button>
	{/snippet}
</Dialog>

<ImageLibraryDialog open={library} value={draft} {extraTabs} title={$_("ui.avatarFromApp")} onupload={upload} onpick={(p) => use(p)} onclose={() => (library = false)} />

<style>
	.fit {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-4);
	}
	.stage {
		border-radius: 50%;
		cursor: grab;
		touch-action: none;
		user-select: none;
	}
	.stage.dragging {
		cursor: grabbing;
	}
	.stage:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 3px;
	}
	.stage :global(img) {
		pointer-events: none;
	}
	.zoom {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
	}
	.zoom input {
		flex: 1;
		accent-color: var(--accent);
	}
	.small {
		display: flex;
		align-items: center;
		gap: var(--space-3);
	}
	.faint {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.grow {
		flex: 1;
	}
	.src-btns {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-2);
	}
</style>
