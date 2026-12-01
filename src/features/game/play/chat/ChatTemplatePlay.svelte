<script lang="ts">
	// 대화 화면 (4-C-1-1, 화면 레지스트리 `chat`): 메신저처럼 대사 기록이 위로 쌓이고, 아래에 선택지·직접 입력.
	// 지도·시간은 보이지 않는다. 진행은 비주얼노벨 화면과 같은 엔진 명령(선택·씬 입력·NPC 대화)이고,
	// 기록은 세션에 저장된 대사 기록(transcript)을 그대로 읽어 두 화면이 같은 기록을 보인다 (4-B-3).
	import { _ } from "svelte-i18n";
	import { onMount, tick } from "svelte";
	import { Channel } from "@tauri-apps/api/core";
	import { DoorOpen, LogOut, Send, Square } from "@lucide/svelte";
	import type { StreamPayload, TranscriptEntry_Serialize as Entry } from "$ipc/bindings";
	import type { GameCommand, NpcReply } from "$features/game/types";
	import { Avatar, Spinner } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { gameStore, assetUrl } from "$features/game/runtime/gameStore.svelte";
	import { runtimeStore } from "$features/game/runtime/runtimeStore.svelte";
	import { playBridge } from "$features/game/runtime/playBridge.svelte";
	import { reportGameError } from "$features/game/errors";
	import type { PlayScreenProps } from "../screens";
	import { replayScript } from "../playUtils";

	let { gameId, sessionId }: PlayScreenProps = $props();

	type ChatPlayPhase = "initializing" | "idle" | "dispatching" | "streaming";
	let entries = $state<Entry[]>([]);
	let phase = $state<ChatPlayPhase>("initializing");
	const busy = $derived(phase !== "idle");
	let streaming = $state("");
	let input = $state("");
	/** AI가 응답에 붙인 제안 선택지 — 백엔드 RenderState.aiChoices에서 복원·동기화된다 */
	const suggested = $derived(runtimeStore.aiChoices);
	let log: HTMLDivElement | undefined = $state();
	let cancelled = false;

	const sceneOpen = $derived(Boolean(runtimeStore.currentSceneId));
	const sceneChat = $derived(Boolean(runtimeStore.state?.sceneChat));
	const activeNpcId = $derived(runtimeStore.activeNpcId ?? null);
	/** 입력을 보낼 곳: 열린 씬(AI 이어가기 가능)이면 서술자, 아니면 대화 중인 NPC. 없으면 입력칸 숨김 */
	const target = $derived<{ kind: "scene" } | { kind: "npc"; id: string } | null>(
		sceneOpen ? (sceneChat ? { kind: "scene" } : null) : activeNpcId ? { kind: "npc", id: activeNpcId } : null,
	);
	/** AI 선택지가 있거나 생성 중이면 정적 씬 선택지를 대체한다 */
	const choices = $derived(activeNpcId || suggested.length > 0 || phase === "streaming" ? [] : (runtimeStore.currentChoices ?? []));
	const idle = $derived(!sceneOpen && !activeNpcId);

	/** 화면에 보일 줄: 이동은 서술, 고른 선택지는 내 말 (비주얼노벨 이어하기와 같은 규칙). 빈 줄은 뺌 */
	const lines = $derived(
		replayScript(entries, gameStore.view)
			.lines.filter((l) => l.text?.trim())
			.map((l, i) => ({ key: i, speaker: l.speaker, text: l.text, mine: l.speaker === "player" })),
	);

	function character(id: string | null) {
		return id ? gameStore.view?.characters.find((c) => c.id === id) : undefined;
	}
	/** 캐릭터의 기본 그림: 서 있는 그림 중 normal → 첫 그림 */
	function portrait(id: string | null): string | null {
		const assets = (gameStore.view?.assets.characters ?? []).filter((a) => a.characterId === id && a.usage === "standing");
		const a = assets.find((x) => x.emotion === "normal") ?? assets[0];
		return a ? assetUrl(a.path) : null;
	}

	async function reload() {
		const page = await call(commands.readTranscript(sessionId, null, 300), { source: "game", silent: true }).catch(() => null);
		if (page) entries = page.entries;
		await tick();
		log?.scrollTo({ top: log.scrollHeight });
	}

	onMount(async () => {
		phase = "initializing";
		try {
			if (!gameStore.view) await gameStore.loadBundle(gameId);
			if (runtimeStore.state?.sessionId !== sessionId) await runtimeStore.loadState(sessionId);
			await reload();
		} finally {
			phase = "idle";
		}
	});

	// 오류는 알림(토스트)으로만 보인다. dispatchCommand는 실패를 직접 알리므로 여기서 다시 알리지 않는다
	async function run(command: GameCommand) {
		if (busy) return;
		phase = "dispatching";
		// 선택지 문구는 고르기 전에 읽어 둔다 (고른 뒤에는 씬이 바뀔 수 있다)
		const choiceText = command.type === "choose" ? runtimeStore.currentChoices.find((c) => c.id === command.choiceId)?.text : undefined;
		let continueWith: string | null = null;
		try {
			await runtimeStore.dispatchCommand(command);
			// 씬이 이어지는 선택지: 비주얼노벨 화면과 같이 고른 문구로 AI 서술을 이어 받는다
			const continues = (runtimeStore.events ?? []).some((e) => e.type === "choiceMade" && e.continuesScene);
			if (continues && choiceText && runtimeStore.state?.sceneChat) continueWith = choiceText;
		} catch (e) {
			console.error("Game command failed:", e);
		} finally {
			phase = "idle";
			await reload();
		}
		if (continueWith) await say(continueWith, true);
	}

	async function say(text = input.trim(), fromChoice = false) {
		const t = target;
		if (!text || !t || busy) return;
		phase = "streaming";
		cancelled = false;
		if (!fromChoice) input = "";
		try {
			const channel = new Channel<StreamPayload>();
			channel.onmessage = (p) => {
				streaming += p.chunk;
				void tick().then(() => log?.scrollTo({ top: log.scrollHeight }));
			};
			const request = t.kind === "scene" ? commands.sceneSay(text, channel) : commands.npcSay(t.id, text, channel);
			const reply = (await call(request, { source: "game", silent: true })) as unknown as NpcReply;
			runtimeStore.setState({ state: reply.state, events: reply.events, history: { entries: [], hasMore: false, oldestSeq: 0 } });
		} catch (e) {
			// 멈춘 것은 오류가 아님. 직접 쓴 말은 입력칸에 되돌려 다시 보낼 수 있게
			if (!cancelled) {
				reportGameError(e, gameStore.project?.id);
				if (!fromChoice) input = text;
			}
		} finally {
			streaming = "";
			phase = "idle";
			await reload();
		}
	}
	async function stop() {
		cancelled = true;
		const tasks = await call(commands.listActiveTasks(), { source: "game", silent: true }).catch(() => []);
		for (const t of tasks.filter((t) => t.feature === "game" && t.ownerRef === sessionId)) void call(commands.cancelTask(t.id), { source: "game", silent: true }).catch(() => {});
	}
	// 오른쪽 패널(이동·행동)도 이 화면을 거쳐 명령을 보내고, 생성 중에는 패널 버튼도 잠근다
	const bridgeRun = (command: GameCommand) => void run(command);
	$effect(() => {
		playBridge.dispatch = bridgeRun;
		return () => {
			if (playBridge.dispatch === bridgeRun) playBridge.dispatch = null;
		};
	});
	$effect(() => {
		playBridge.loading = busy;
	});

	function pickSuggested(text: string) {
		void say(text);
	}
</script>

<div class="chat-play sc-game-chat">
	<div class="log" bind:this={log}>
		{#each lines as l (l.key)}
			{#if l.mine}
				<p class="me sc-game-chat-me">{l.text}</p>
			{:else if l.speaker}
				{@const c = character(l.speaker)}
				<div class="them sc-game-chat-them">
					<Avatar name={c?.name ?? "?"} src={portrait(l.speaker)} size={36} />
					<div>
						<b>{c?.name ?? l.speaker}</b>
						<p>{l.text}</p>
					</div>
				</div>
			{:else}
				<p class="narr sc-game-chat-narration">{l.text}</p>
			{/if}
		{/each}
		{#if streaming}<p class="narr live">{streaming}</p>
		{:else if busy}<p class="narr live"><Spinner label={$_("gameUi.generatingAria")} /></p>{/if}
	</div>

	<div class="dock">
		{#if choices.length}
			<ol class="choices" aria-label={$_("gameUi.choicesAria")}>
				{#each choices as c (c.id)}
					<li><button type="button" disabled={busy} onclick={() => run({ type: "choose", choiceId: c.id })}>{c.text}</button></li>
				{/each}
			</ol>
		{/if}
		{#if suggested.length}
			<ol class="choices suggest" aria-label={$_("gameUi.suggestAria")}>
				{#each suggested as s, i (i)}
					<li><button type="button" disabled={busy} onclick={() => pickSuggested(s)}>{s}</button></li>
				{/each}
			</ol>
		{/if}
		{#if idle && runtimeStore.nearbyCharacters.length}
			<ul class="acts" aria-label={$_("gameUi.nextActionsAria")}>
				{#each runtimeStore.nearbyCharacters as c (c.id)}
					<li><button type="button" disabled={busy} onclick={() => run({ type: "talk", gameCharacterId: c.id })}>{$_("gameUi.talkToAction", { values: { name: c.name } })}</button></li>
				{/each}
			</ul>
		{:else if idle && !choices.length && !busy}
			<p class="idle">{$_("gameUi.nothingToDo")}</p>
		{/if}
		{#if target}
			<form
				class="input"
				onsubmit={(e) => {
					e.preventDefault();
					void say();
				}}
			>
				<input bind:value={input} placeholder={$_("gameUi.inputPlaceholder")} aria-label={$_("gameUi.inputAria")} disabled={busy} />
				{#if phase === "streaming"}
					<button type="button" class="primary" onclick={stop}><Square />{$_("gameUi.stopBtn")}</button>
				{:else}
					<button type="submit" class="primary" disabled={busy || !input.trim()}><Send />{$_("gameUi.sendBtn")}</button>
				{/if}
			</form>
		{/if}
		<div class="end">
			{#if activeNpcId}<button type="button" disabled={busy} onclick={() => run({ type: "stopTalk" })}><LogOut />{$_("gameUi.stopTalkBtn")}</button>{/if}
			{#if sceneOpen && sceneChat}<button type="button" disabled={busy} onclick={() => run({ type: "endScene" })}><DoorOpen />{$_("gameUi.endSceneBtn")}</button>{/if}
		</div>
	</div>
</div>

<style>
	.chat-play {
		display: flex;
		flex-direction: column;
		height: 100%;
		max-width: var(--page-reading);
		margin: 0 auto;
	}
	.log {
		flex: 1;
		min-height: 0;
		overflow: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-4);
	}
	.log p {
		margin: 0;
		white-space: pre-wrap;
	}
	.me {
		align-self: flex-end;
		max-width: 80%;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-lg);
		background: var(--accent-soft);
	}
	.them {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--space-2);
		max-width: 85%;
	}
	.them b {
		font-size: var(--text-sm);
	}
	.them p {
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-lg);
		background: var(--surface-2);
	}
	.narr {
		align-self: center;
		max-width: 90%;
		color: var(--text-muted);
		font-style: italic;
		text-align: center;
	}
	.live {
		opacity: 0.8;
	}
	.dock {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-4) var(--space-4);
		border-top: 1px solid var(--border);
	}
	.choices,
	.acts {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.choices button,
	.acts button,
	.end button,
	.input button {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.choices button {
		width: 100%;
	}
	/* 생성 중에는 잠긴 것이 보이게 */
	.dock button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.suggest button {
		border-style: dashed;
	}
	.input {
		display: flex;
		gap: var(--space-2);
	}
	.input input {
		flex: 1;
		min-width: 0;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		color: inherit;
		font: inherit;
	}
	.input .primary {
		background: var(--accent);
		color: var(--text-on-accent);
		border-color: transparent;
	}
	.end {
		display: flex;
		gap: var(--space-2);
		justify-content: flex-end;
	}
	.end:empty {
		display: none;
	}
	.idle {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	:global(.chat-play svg) {
		width: 16px;
		height: 16px;
	}
</style>
