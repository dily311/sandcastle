<script lang="ts">
	import { _ } from "svelte-i18n";
	import { AudioLines, ChevronLeft, ChevronRight, ChevronsRight, Clock, Copy, DoorOpen, Ellipsis, EyeOff, ImagePlus, Languages, LogOut, MapPin, Maximize2, MessageCircle, Minimize2, Pencil, Play, RefreshCw, ScrollText, Search, Send, Square, Volume2, VolumeX } from "@lucide/svelte";
	import type { PlayAction } from "../playUtils";
	import { ContextMenu, HtmlView, type MenuItem } from "$shared/ui";
	import { layout } from "$app/layout.svelte";
	import { wholeHtmlBlock } from "$shared/html/blocks";
	import type { Choice, StageLine } from "$features/game/types";
	import { isNarration } from "../playUtils";

	// 화면 아래 대사창: 대사 읽기 → 다 읽으면 선택지 / 대화 입력
	type Props = {
		/** 대사창(독) 높이를 알림: 좁은 화면에서 캐릭터를 그 위에 세우려고 */
		onDockHeight?: (h: number) => void;
		show: boolean;
		line: StageLine | null;
		speakerName: string | null;
		sceneDescription: string | null;
		choices: Choice[];
		npcChoices: string[];
		canSendInput: boolean;
		canStopTalk: boolean;
		/** 할 일이 없을 때(대사·선택지·입력 없음) 보여줄 이동·행동 목록 */
		actions?: PlayAction[];
		/** 열린 씬을 끝낼 수 있는가 (씬 입력을 쓸 수 있는 씬) */
		canEndScene?: boolean;
		inputPlaceholder?: string;
		inputValue: string;
		lineIndex: number;
		lineCount: number;
		scriptFinished: boolean;
		isReadingScript: boolean;
		isLoading: boolean;
		onStageClick: () => void;
		onPrevious: () => void;
		onAdvance: () => void;
		onChoose: (choiceId: string) => void;
		onNpcChoice: (text: string) => void;
		onInputChange: (value: string) => void;
		onSubmitInput: () => void;
		/** 받는 중에 멈추기 (보내기 버튼 자리에) — 5-E-13 */
		onCancel?: () => void;
		/** 보내기 실패: 닫을 때까지 대사창에 남긴다 (알림은 금방 사라져 놓치기 쉬움) */
		sendError?: string | null;
		onRetry?: () => void;
		onDismissError?: () => void;
		onStopTalk: () => void;
		onEndScene?: () => void;
		// ---- 대사창 아래 동작 줄 ----
		autoAdvance: boolean;
		bgmMuted: boolean;
		focusMode: boolean;
		onCopy: () => void;
		onToggleAuto: () => void;
		onSkip: () => void;
		onHide: () => void;
		onLog: () => void;
		onToggleMute: () => void;
		onToggleFocus: () => void;
		// ---- 메시지 고치기 · 다시 만들기 (마지막 AI 응답이 무대에 있을 때) ----
		canEditMessage: boolean;
		editing: boolean;
		editDraft: string;
		onEdit: () => void;
		onEditInput: (value: string) => void;
		onEditSave: () => void;
		onEditCancel: () => void;
		onRegenerate: () => void;
		// ---- 코어 플러그인 AI 도구 (켜진 것만 버튼이 보임) ----
		onTranslate?: () => void;
		translating?: boolean;
		/** 지금 줄이 번역문으로 보이는 중 */
		translated?: boolean;
		onSpeak?: () => void;
		speaking?: boolean;
		onDraw?: () => void;
		drawing?: boolean;
	};
	let p: Props = $props();
	let dockH = $state(0);
	$effect(() => p.onDockHeight?.(p.show ? dockH : 0));
	const actionIcon = { talk: MessageCircle, look: Search, move: MapPin, wait: Clock } as const;

	const narration = $derived(isNarration(p.line));
	/** 이 줄이 통째로 HTML 코드 블록이면 그 코드 (백엔드 대본 파서가 코드 블록을 한 줄로 둔다) */
	const htmlCode = $derived(p.line ? wholeHtmlBlock(p.line.text) : null);
	const text = $derived(p.line ? p.line.text || "…" : (p.sceneDescription ?? $_("gameUi.sceneStarted")));
	const hasChoices = $derived(p.scriptFinished && !p.editing && !p.isLoading && (p.choices.length > 0 || p.npcChoices.length > 0));
	/** 선택지나 입력칸이 뜰 때도 마지막 대사를 대사창 안에 유지해 맥락을 잃지 않게 함 */
	const showLine = $derived(Boolean(p.line || p.sceneDescription) && (!p.scriptFinished || hasChoices || p.canSendInput));

	// ---- 대사 동작 메뉴: 데스크톱은 대사창 오른쪽 클릭, 휴대폰은 대사창을 길게 누르면 바텀 시트 (⋯ 버튼으로도 열림) ----
	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const menuItems = $derived<MenuItem[]>([
		{ label: $_("gameUi.copyLineAria"), icon: Copy, disabled: !showLine, onselect: p.onCopy },
		{ label: $_("gameUi.editReplyTitle"), icon: Pencil, disabled: !p.canEditMessage || p.editing, onselect: p.onEdit },
		{ label: $_("gameUi.regenReplyTitle"), icon: RefreshCw, disabled: !p.canEditMessage, onselect: p.onRegenerate },
		{ label: p.translated ? $_("gameUi.showOrigTitle") : $_("gameUi.translateLineTitle"), icon: Languages, visible: !!p.onTranslate, checked: p.translated, disabled: !showLine || p.translating, onselect: () => p.onTranslate?.() },
		{ label: p.speaking ? $_("gameUi.stopSpeakTitle") : $_("gameUi.speakLineTitle"), icon: AudioLines, visible: !!p.onSpeak, checked: p.speaking, disabled: !showLine, onselect: () => p.onSpeak?.() },
		{ label: $_("gameUi.drawSceneTitle"), icon: ImagePlus, visible: !!p.onDraw, disabled: !showLine || p.drawing, onselect: () => p.onDraw?.() },
		{ label: p.autoAdvance ? $_("gameUi.stopAutoTitle") : $_("gameUi.autoTitle"), icon: p.autoAdvance ? Square : Play, separator: true, onselect: p.onToggleAuto },
		{ label: $_("gameUi.skipAria"), icon: ChevronsRight, disabled: !p.isReadingScript, onselect: p.onSkip },
		{ label: $_("gameUi.logAria"), icon: ScrollText, separator: true, onselect: p.onLog },
		{ label: $_("gameUi.hideUiAria"), icon: EyeOff, onselect: p.onHide },
		{ label: p.bgmMuted ? $_("gameUi.unmuteTitle") : $_("gameUi.muteTitle"), icon: p.bgmMuted ? VolumeX : Volume2, onselect: p.onToggleMute },
		// 좁은 화면은 사이드바가 서랍이라 집중 모드가 뜻이 없음
		{ label: p.focusMode ? $_("gameUi.focusOffTitle") : $_("gameUi.focusOnTitle"), icon: p.focusMode ? Minimize2 : Maximize2, visible: !layout.narrow, checked: p.focusMode, onselect: p.onToggleFocus },
	]);
	/** 입력칸·편집칸은 브라우저 기본 메뉴(붙여넣기 등)를 그대로 둔다 */
	const isField = (t: EventTarget | null) => t instanceof HTMLElement && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable);
	function onContextMenu(e: MouseEvent) {
		if (isField(e.target)) return;
		e.preventDefault();
		// 휴대폰은 보통 길게 누르기 타이머가 먼저 연다. WebView가 타이머 전에 contextmenu를 보내면(누르기가 취소됨) 여기서 연다
		if (layout.mobile) {
			if (menu) return;
			clearPress();
			longPressed = true;
		}
		menu = { x: e.clientX, y: e.clientY };
	}
	let pressTimer: ReturnType<typeof setTimeout> | undefined;
	let pressStart: { x: number; y: number } | null = null;
	/** 길게 눌러 메뉴를 연 뒤 따라오는 click은 대사 넘기기로 쓰지 않는다 */
	let longPressed = false;
	function clearPress() {
		clearTimeout(pressTimer);
		pressTimer = undefined;
		pressStart = null;
	}
	function onPressDown(e: PointerEvent) {
		if (!layout.mobile || isField(e.target)) return;
		clearPress();
		longPressed = false;
		pressStart = { x: e.clientX, y: e.clientY };
		pressTimer = setTimeout(() => {
			longPressed = true;
			menu = { x: e.clientX, y: e.clientY };
		}, 450);
	}
	function onPressMove(e: PointerEvent) {
		if (pressStart && Math.hypot(e.clientX - pressStart.x, e.clientY - pressStart.y) > 10) clearPress();
	}
	function onLineClick() {
		if (longPressed) {
			longPressed = false;
			return;
		}
		p.onStageClick();
	}
	function openMenuFrom(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.right, y: r.top - 4, align: "end" };
	}

	function submit(e: SubmitEvent) {
		e.preventDefault();
		p.onSubmitInput();
	}
</script>

{#if p.show}
	<div class="dock" bind:offsetHeight={dockH}>
	{#if hasChoices}
		<div class="choice-stack">
			{#if p.choices.length}
				<ol class="choices" aria-label={$_("gameUi.choicesAria")}>
					{#each p.choices as choice, i (choice.id)}
						<li>
							<button class="choice" disabled={p.isLoading} onclick={() => p.onChoose(choice.id)}>
								<span class="choice-ic" aria-hidden="true"><MessageCircle fill="currentColor" /></span>
								<span class="choice-txt">{choice.text}</span>
								<kbd>{i + 1}</kbd>
							</button>
						</li>
					{/each}
				</ol>
			{/if}
			{#if p.npcChoices.length}
				<ol class="choices suggest" aria-label={$_("gameUi.suggestAria")}>
					{#each p.npcChoices as choice, i (`${i}:${choice}`)}
						<li>
							<button class="choice" disabled={p.isLoading} onclick={() => p.onNpcChoice(choice)}>
								<span class="choice-ic" aria-hidden="true"><MessageCircle fill="currentColor" /></span>
								<span class="choice-txt">{choice}</span>
								<kbd>{p.choices.length + i + 1}</kbd>
							</button>
						</li>
					{/each}
				</ol>
			{/if}
		</div>
	{/if}
	<!-- svelte-ignore a11y_no_static_element_interactions (같은 메뉴를 ⋯ 버튼으로도 열 수 있음) -->
	<section
		class="dialogue"
		aria-live="polite"
		oncontextmenu={onContextMenu}
		onpointerdown={onPressDown}
		onpointermove={onPressMove}
		onpointerup={clearPress}
		onpointerleave={clearPress}
		onpointercancel={clearPress}
	>
		{#if p.editing}
			<!-- 메시지 전체를 고침: 한 줄에 하나씩, 대사는 `이름: 내용`, 지문은 이름 없이 -->
			<div class="edit">
				<textarea
					value={p.editDraft}
					oninput={(e) => p.onEditInput(e.currentTarget.value)}
					onkeydown={(e) => {
						if (e.key === "Escape") p.onEditCancel();
						if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) p.onEditSave();
					}}
					rows="5"
					aria-label={$_("gameUi.editMsgAria")}
				></textarea>
				<div class="edit-foot">
					<span>{$_("gameUi.editHint")} <code>{$_("gameUi.editFormat")}</code> {$_("gameUi.editSaveHint")}</span>
					<button class="g-btn" type="button" onclick={p.onEditCancel}>{$_("common.cancel")}</button>
					<button class="g-btn primary" type="button" disabled={p.isLoading || !p.editDraft.trim()} onclick={p.onEditSave}>{$_("common.save")}</button>
				</div>
			</div>
		{:else}
			{#if showLine}
				{#if !narration && p.speakerName}<span class="speaker">{p.speakerName}</span>{/if}
				{#if htmlCode}<div class="html-line"><HtmlView code={htmlCode} /></div>{/if}
				<button class="line" type="button" onclick={onLineClick} disabled={!p.isReadingScript} title={p.isReadingScript ? $_("gameUi.nextSpaceTitle") : undefined}>
					<span class:narration>{htmlCode ? "" : text}</span>
					{#if p.isReadingScript}<span class="next-mark" aria-hidden="true">▼</span>{/if}
				</button>
			{/if}
			{#if p.sendError}
				<p class="send-err" role="alert">
					<span>{$_("gameUi.sendErrPrefix", { values: { msg: p.sendError } })}</span>
					{#if p.onRetry}<button class="g-btn" type="button" disabled={p.isLoading} onclick={p.onRetry}><RefreshCw />{$_("gameUi.retryBtn")}</button>{/if}
					<button class="g-icon" type="button" aria-label={$_("gameUi.dismissErrAria")} onclick={p.onDismissError}>×</button>
				</p>
			{/if}
			{#if p.scriptFinished}
				{#if p.canSendInput}
					<form class="say" onsubmit={submit}>
						<input
							value={p.inputValue}
							oninput={(e) => p.onInputChange(e.currentTarget.value)}
							placeholder={p.inputPlaceholder ?? $_("gameUi.inputPlaceholder")}
							aria-label={p.inputPlaceholder ?? $_("gameUi.inputAria")}
							disabled={p.isLoading}
						/>
						{#if p.isLoading && p.onCancel}
							<button class="g-btn primary send" type="button" aria-label={$_("gameUi.stopBtn")} title={$_("gameUi.stopBtn")} onclick={p.onCancel}><Square /></button>
						{:else}
							<button class="g-btn primary send" type="submit" aria-label={$_("gameUi.sendBtn")} title={$_("gameUi.sendBtn")} disabled={p.isLoading || !p.inputValue.trim()}><Send /></button>
						{/if}
					</form>
				{:else if !p.choices.length && !p.npcChoices.length}
					{#if p.actions?.length}
						<ul class="acts" aria-label={$_("gameUi.nextActionsAria")}>
							{#each p.actions as action (action.id)}
								{@const Icon = actionIcon[action.kind]}
								<li>
									<button class="act-chip" type="button" disabled={p.isLoading || action.disabled} title={action.hint} onclick={action.run}>
										<Icon /><span>{action.label}</span>{#if action.hint}<small>{action.hint}</small>{/if}
									</button>
								</li>
							{/each}
						</ul>
					{:else if !showLine}
						<p class="idle">{$_("gameUi.nothingToDo")}</p>
					{/if}
				{/if}
			{:else if p.isLoading && !showLine}
				<p class="idle">{$_("gameUi.loadingScene")}</p>
			{/if}
		{/if}

		{#if !p.editing}
			<div class="foot">
				{#if p.lineCount > 0}
					<button class="g-icon" aria-label={$_("gameUi.prevLineAria")} title={$_("gameUi.prevLineAria")} onclick={p.onPrevious} disabled={p.isLoading || (p.lineIndex === 0 && !p.scriptFinished)}><ChevronLeft /></button>
					<span class="progress" aria-label={$_("gameUi.progressAria")}>
						<span class="bar"><i style:width="{(Math.min(p.lineIndex + 1, p.lineCount) / p.lineCount) * 100}%"></i></span>
						{Math.min(p.lineIndex + 1, p.lineCount)} / {p.lineCount}
					</span>
					<button class="g-icon" aria-label={$_("gameUi.nextLineAria")} title={$_("gameUi.nextLineAria")} onclick={p.onAdvance} disabled={p.isLoading || !p.isReadingScript}><ChevronRight /></button>
				{/if}
				<span class="sp"></span>
				{#if p.canStopTalk}<button class="g-btn stop" type="button" disabled={p.isLoading} onclick={p.onStopTalk}><LogOut />{$_("gameUi.stopTalkBtn")}</button>{/if}
				{#if p.canEndScene && p.onEndScene}<button class="g-btn stop" type="button" disabled={p.isLoading} onclick={p.onEndScene} title={$_("gameUi.endSceneTitle")}><DoorOpen />{$_("gameUi.endSceneBtn")}</button>{/if}
				<button class="g-icon" type="button" aria-label={$_("gameUi.dialogueActionsAria")} title={$_("gameUi.dialogueActionsAria")} aria-haspopup="menu" aria-expanded={!!menu} onclick={openMenuFrom}><Ellipsis /></button>
			</div>
		{/if}
	</section>
	</div>
{/if}
<ContextMenu at={menu} items={menuItems} label={$_("gameUi.dialogueActionsAria")} sheet onclose={() => (menu = null)} />

<style>
	/* 대사창 (+ 위에 뜨는 선택지) */
	.dock {
		position: absolute;
		z-index: calc(var(--z-stage-ui) + 10);
		left: 50%;
		bottom: 10px;
		transform: translateX(-50%);
		width: min(920px, calc(100% - 28px));
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.edit {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.edit textarea {
		width: 100%;
		min-height: 110px;
		padding: 10px 12px;
		border: 1px solid var(--game-border);
		border-radius: 10px;
		background: var(--game-surface-hover);
		color: var(--game-text-main);
		font: inherit;
		font-size: 15px;
		line-height: 1.6;
		resize: vertical;
	}
	.edit textarea:focus {
		outline: none;
		border-color: var(--game-accent-border);
	}
	.edit-foot {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.edit-foot span {
		flex: 1;
		font-size: 12px;
		color: var(--game-text-muted);
	}
	.edit-foot code {
		font-family: var(--font-mono);
		font-size: 11px;
	}
	.dialogue {
		position: relative;
		padding: 18px 20px 12px;
		border: 1px solid var(--game-border);
		border-radius: 18px;
		background: var(--game-dialogue-bg);
		box-shadow: var(--game-shadow-dialogue);
		backdrop-filter: blur(14px);
		/* 길게 누르면 글 고르기·시스템 메뉴 대신 대사 동작 시트가 열리게 */
		-webkit-touch-callout: none;
		user-select: none;
	}
	.dialogue :is(input, textarea) {
		user-select: text;
	}
	/* 보내기·멈추기는 아이콘만 (좁은 화면에서 글자가 두 줄로 깨지지 않게) */
	.say .send {
		flex: none;
		width: 44px;
		padding: 0;
		justify-content: center;
	}
	.speaker {
		position: absolute;
		top: -14px;
		left: 20px;
		padding: 4px 14px;
		border: 1px solid var(--game-accent-border);
		border-radius: 999px;
		background: var(--game-speaker-bg, color-mix(in oklab, var(--accent) 35%, #141518));
		color: var(--game-speaker-text, var(--game-text-primary));
		font-size: 14px;
		font-weight: 700;
		letter-spacing: 0.01em;
	}
	.line {
		position: relative;
		display: block;
		width: 100%;
		min-height: 74px;
		padding: 4px 22px 4px 0;
		border: none;
		background: none;
		color: var(--game-text-primary);
		font: inherit;
		font-size: var(--vn-font-size, 17px);
		line-height: 1.75;
		text-align: left;
		white-space: pre-wrap;
		cursor: pointer;
	}
	/* 대사창 스타일 변형: 하단 풀바 / 클래식 이중 테두리 */
	:global(.vn-player[data-vn-box="bar"]) .dock {
		bottom: 0;
		width: 100%;
		gap: 0;
	}
	:global(.vn-player[data-vn-box="bar"]) .dialogue {
		border-left: none;
		border-right: none;
		border-bottom: none;
		border-radius: 0;
		padding: 18px clamp(18px, 4vw, 48px) 10px;
	}
	:global(.vn-player[data-vn-box="bar"]) .choice-stack {
		right: clamp(14px, 4vw, 44px);
	}
	:global(.vn-player[data-vn-box="classic"]) .dialogue {
		border: 2px solid var(--game-border);
		outline: 1px solid var(--game-border-subtle);
		outline-offset: -5px;
		border-radius: 8px;
	}
	:global(.vn-player[data-vn-box="classic"]) .speaker {
		border-radius: 6px;
		border-width: 2px;
	}
	.line:disabled {
		cursor: default;
	}
	.html-line {
		max-height: 50vh;
		overflow: auto;
	}
	.narration {
		color: var(--game-text-secondary);
		font-style: italic;
	}
	.next-mark {
		position: absolute;
		right: 0;
		bottom: 4px;
		color: var(--game-accent);
		font-size: 11px;
		animation: bob 1.2s ease-in-out infinite;
	}
	@keyframes bob {
		50% {
			transform: translateY(3px);
			opacity: 0.6;
		}
	}
	/* 선택지: 대사창 바깥 우측 상단에 원신/비주얼노벨 스타일의 둥근 플로팅 필로 표시 */
	.choice-stack {
		position: absolute;
		right: 0;
		bottom: calc(100% + 14px);
		z-index: 2;
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 8px;
		width: min(420px, 100%);
		max-height: 44vh;
		overflow-y: auto;
		padding: 2px;
		pointer-events: none;
		animation: choiceIn 180ms var(--ease);
	}
	@keyframes choiceIn {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
	}
	.choices {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 8px;
		width: 100%;
	}
	.choices li {
		display: flex;
		justify-content: flex-end;
		width: 100%;
	}
	.send-err {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 8px 0 4px;
		padding: 8px 10px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--danger, #e5484d) 18%, transparent);
		color: inherit;
		font-size: 0.9em;
	}
	.send-err span {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.choice {
		pointer-events: auto;
		display: flex;
		align-items: center;
		gap: 11px;
		width: fit-content;
		min-width: min(260px, 100%);
		max-width: 100%;
		min-height: 44px;
		padding: 10px 16px 10px 12px;
		border: 1px solid color-mix(in oklab, var(--game-border, rgb(255 255 255 / 0.2)) 85%, rgb(255 255 255 / 0.22));
		border-radius: 22px;
		background: color-mix(in oklab, var(--game-panel-bg, rgb(18 22 30 / 0.88)) 90%, transparent);
		backdrop-filter: blur(14px);
		-webkit-backdrop-filter: blur(14px);
		box-shadow: 0 6px 20px rgb(0 0 0 / 0.34);
		color: var(--game-text-primary, #f4f6fa);
		font: inherit;
		font-size: 14.5px;
		font-weight: 500;
		line-height: 1.4;
		text-align: left;
		cursor: pointer;
		transition:
			background 140ms ease,
			border-color 140ms ease,
			transform 140ms ease,
			box-shadow 140ms ease;
	}
	.choice:hover:not(:disabled),
	.choice:focus-visible:not(:disabled) {
		border-color: color-mix(in oklab, var(--game-accent, #7dd3fc) 72%, white);
		background: color-mix(in oklab, var(--game-accent-soft, rgb(56 189 248 / 0.24)) 45%, var(--game-panel-bg, rgb(20 26 38 / 0.94)));
		box-shadow: 0 8px 24px rgb(0 0 0 / 0.42);
		transform: translateX(-4px);
		outline: none;
	}
	.choice:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.choice-ic {
		flex: none;
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: rgb(255 255 255 / 0.14);
		color: var(--game-text-primary, #fff);
	}
	.choice-ic :global(svg) {
		width: 14px;
		height: 14px;
	}
	.choice-txt {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.suggest .choice {
		border-style: solid;
		border-color: color-mix(in oklab, var(--game-accent-border, rgb(255 255 255 / 0.28)) 80%, transparent);
	}
	kbd {
		flex: none;
		display: grid;
		place-items: center;
		min-width: 20px;
		height: 20px;
		padding: 0 5px;
		border-radius: 999px;
		background: rgb(255 255 255 / 0.1);
		color: var(--game-text-muted);
		font-family: var(--font-mono);
		font-size: 11px;
		font-weight: 600;
	}
	.say {
		display: flex;
		gap: 8px;
		margin-top: 8px;
	}
	.say input {
		flex: 1;
		height: 40px;
		padding: 0 14px;
		border: 1px solid var(--game-border);
		border-radius: 10px;
		background: var(--bg-sunken);
		color: var(--game-text-primary);
		font: inherit;
		font-size: 15px;
		outline: none;
	}
	.say input:focus {
		border-color: var(--game-accent-border);
	}
	.say .g-btn {
		height: 40px;
	}
	.idle {
		margin: 4px 0 6px;
		color: var(--game-text-muted);
		font-size: 14px;
	}
	.acts {
		display: flex;
		flex-direction: column;
		gap: 6px;
		margin: 4px 0 6px;
		padding: 0;
		list-style: none;
	}
	.act-chip {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		min-height: 40px;
		padding: 8px 14px;
		border: 1px solid var(--game-border);
		border-radius: 12px;
		background: var(--surface-hover);
		color: var(--game-text-main);
		font: inherit;
		font-size: 15px;
		text-align: left;
		cursor: pointer;
	}
	.act-chip :global(svg) {
		width: 16px;
		height: 16px;
		flex: none;
		color: var(--game-text-muted);
	}
	.act-chip span {
		flex: 1;
		min-width: 0;
	}
	.act-chip small {
		flex: none;
		color: var(--game-text-muted);
		font-size: 12px;
	}
	.act-chip:hover:not(:disabled) {
		border-color: var(--game-text-muted);
	}
	.act-chip:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.foot {
		display: flex;
		align-items: center;
		gap: 6px;
		margin-top: 8px;
		padding-top: 8px;
		border-top: 1px solid var(--game-border-subtle);
	}
	.progress {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		color: var(--game-text-dim);
		font-size: 12px;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.bar {
		flex: 0 1 90px;
		min-width: 24px;
		width: 90px;
		height: 3px;
		border-radius: 3px;
		background: var(--surface-hover);
		overflow: hidden;
	}
	.bar i {
		display: block;
		height: 100%;
		background: var(--game-accent);
	}
	.sp {
		flex: 1;
	}
	.stop {
		flex: none;
		height: 30px;
		font-size: 13px;
		white-space: nowrap;
	}
	@media (max-width: 620px) {
		.dialogue {
			padding: 16px 14px 10px;
		}
		.line {
			font-size: 15px;
		}
		.choice-stack {
			width: min(340px, 100%);
			bottom: calc(100% + 10px);
		}
		.choice {
			min-width: 0;
			font-size: 14px;
			padding: 9px 14px 9px 10px;
		}
		.choice kbd {
			display: none;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.next-mark {
			animation: none;
		}
	}
</style>
