import { operation } from "$app/operation";
import { announce } from "$shared/stores/announce.svelte";
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
// 열린 대화 하나: 메시지 목록, 보내기·다시 생성·멈추기(스트리밍), 스와이프, 수정·숨김·챕터·삭제
// 메시지 저장은 백엔드(chat_send / chat_regenerate)가 하고, 여기서는 결과만 반영한다.
import { Channel } from "@tauri-apps/api/core";
import type { Message_Serialize, StreamPayload } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { onEvent } from "$shared/ipc/events";
import { library } from "./library.svelte";
import { plugins } from "$shared/stores/plugins.svelte";
import { renderInlineScripts, type InlineContext } from "$features/slash/inline";
import { afterReply } from "$shared/stores/aiTools.svelte";

export type Message = Message_Serialize;

export interface Swipe {
	content: string;
	meta?: Record<string, unknown>;
	createdAt?: number;
	updatedAt?: number;
}
interface SceneOffer {
	action: "meet" | "back";
	conversationId: string;
}
export interface MessageMeta {
	sender?: { type?: string; name?: string; id?: string };
	info?: {
		model?: string;
		apiProfileId?: string;
		presetId?: string;
		genStarted?: number;
		genFinished?: number;
		sceneSuggestion?: SceneOffer;
		cancelled?: boolean;
		outputTokens?: number | null;
		tokens?: number | null;
	};
	images?: { key: string; imageId: string; path: string }[];
	swipes?: Swipe[];
	swipeId?: number;
	hidden?: boolean;
	/** 이 메시지부터 새 챕터 (챕터 제목) */
	chapter?: string;
	/** 붙인 이미지 (파일 경로) */
	attachments?: string[];
	[k: string]: unknown;
}

export function metaOf(m: Message): MessageMeta {
	return (m.meta && typeof m.meta === "object" ? m.meta : {}) as MessageMeta;
}

const src = { source: "chat" };

// 열려 있는 대화들. 이 화면이 기다리지 않은 응답(앱 재시작 후 다시 만든 응답 등)이 저장되면 새로 불러온다.
const open = new Set<WeakRef<ChatSession>>();
let listening = false;
function watchDone() {
	if (listening) return;
	listening = true;
	void onEvent<{ conversationId: string; fullMessage?: string }>("chat:dialogue:done", ({ conversationId, fullMessage }) => {
		let shown = false;
		for (const ref of open) {
			const s = ref.deref();
			if (!s) open.delete(ref);
			else if (s.convId === conversationId) {
				shown = true;
				if (!s.busy) void s.load({ quiet: true }).then(() => s.finishExternalReply()).catch(() => {});
			}
		}
		// 보고 있는 대화의 응답이 끝나면 화면 읽기에 한 번 (5-C-3-5, Q6 ⑤) — 읽씹(빈 메시지)은 알리지 않는다
		if (shown && (fullMessage === undefined || fullMessage.trim().length > 0)) {
			const conv = library.conversations.find((c) => c.id === conversationId);
			const name = library.characters.find((c) => c.id === conv?.characterId)?.name ?? "AI";
			announce(get(_)("a11y.replyArrived", { values: { name } }));
		}
		void library.refresh(conversationId);
	});
	// 요약이 챕터를 붙였으면 (M53) 기다리는 응답이 없을 때 다시 불러온다
	void onEvent<{ conversationId: string }>("chat:chapters", ({ conversationId }) => {
		for (const ref of open) {
			const s = ref.deref();
			if (s && s.convId === conversationId && !s.busy) void s.load({ quiet: true }).catch(() => {});
		}
	});
	void onEvent<{ conversationId: string; active: boolean }>("chat:rewriting", ({ conversationId, active }) => {
		for (const ref of open) {
			const s = ref.deref();
			if (s && s.convId === conversationId) s.rewriting = active;
		}
	});
}

/** 진행 중인 응답 (판별 유니온: 종류별 필수 필드를 컴파일 시점에 보장) */
export type Live =
	| {
			/** send: 새 응답 */
			kind: "send";
			voiceCall?: boolean;
			text: string;
			/** 저장 전 보여줄 내 입력 */
			userText?: string;
			/** 저장 전 보여줄 첨부 이미지 (미리보기 주소) */
			userImages?: string[];
			/** 엔진이 생성을 시작함 (첫 신호를 받음). 그 전에는 "입력 중"을 띄우지 않는다 */
			started?: boolean;
	  }
	| {
			/** regenerate: 기존 메시지 다시 만들기 */
			kind: "regenerate";
			text: string;
			targetId: string;
	  }
	| {
			/** continue: 마지막 AI 메시지 뒤에 이어 쓰기 */
			kind: "continue";
			text: string;
			targetId: string;
			/** 이어 쓰기: 받은 조각 앞에 보일 원래 글 */
			base: string;
	  }
	| {
			/** peek: 폰 엿보기 (AI가 두 사람 몫을 모두 씀) */
			kind: "peek";
			text: string;
	  };

/** 받은 조각을 나눠 붙이는 간격 (ms) */
const REVEAL_TICK_MS = 30;

export class ChatSession {
	messages = $state<Message[]>([]);
	loading = $state(true);
	live = $state<Live | null>(null);
	/** 자동 재생성이 새 스와이프를 만드는 중 (백엔드 chat:rewriting 신호와 실행 중 작업으로) */
	rewriting = $state(false);
	/** 후처리를 이미 돌린 응답 (id:스와이프) — 자동 재생성이 끝나 다시 불러와도 한 번만 */
	private afterDone = new Set<string>();
	// A historical reply loaded from a fork or a reopened room must not prompt again.
	private suggestedReply = $state<{ id: string; generation?: number; content: string } | null>(null);
	get sceneOffer() {
		const m = this.last;
		if (!m || m.role !== "assistant" || this.suggestedReply?.id !== m.id || this.suggestedReply.content !== m.content) return;
		const { info, hidden } = metaOf(m);
		if (hidden || !info || info.genFinished !== this.suggestedReply.generation) return;
		return info.sceneSuggestion;
	}
	dismissSceneOffer() {
		this.suggestedReply = null;
	}
	/** 화면용 글 (표시용 정규식을 거치고 {{char}}·{{user}}를 이름으로). 없으면 원문을 보임 */
	display = $state<Record<string, string>>({});
	private displaySig = "";

	constructor(readonly convId: string) {
		open.add(new WeakRef(this));
		watchDone();
	}

	/** 메시지가 바뀌면 화면용 글을 다시 받음 (화면의 $effect에서 부름) */
	async refreshDisplay(key = "", start = 0) {
		// 표시 정규식의 깊이는 마지막 메시지부터 세므로 앞쪽을 건너뛰어도 같다.
		const list = this.messages.slice(start);
		const scripts = plugins.on("slash");
		const conv = scripts ? library.conversation(this.convId) : undefined;
		const context: InlineContext | undefined = conv ? {
			char: library.character(conv.characterId)?.name,
			user: library.persona(library.convPersonaId(conv))?.name,
			variables: (conv.meta as { variables?: Record<string, unknown> } | null)?.variables,
		} : undefined;
		const sig = key + "#" + (scripts ? JSON.stringify(context) : "") + "#" + list.map((m) => `${m.id}:${m.updatedAt}:${m.content.length}`).join("|");
		if (sig === this.displaySig) return;
		this.displaySig = sig;
		if (!list.length) {
			this.display = {};
			return;
		}
		const out = await call(commands.displayMessages(this.convId, list.map((m) => ({ role: m.role, content: m.content }))), { ...src, silent: true }).catch(() => null);
		if (sig !== this.displaySig) return;
		if (!out) {
			this.displaySig = "";
			return;
		}
		if (scripts) {
			for (const [i, text] of out.entries()) {
				if (!text.includes("<%")) continue;
				out[i] = await renderInlineScripts(text, context);
				if (sig !== this.displaySig) return;
			}
		}
		this.display = Object.fromEntries(list.map((m, i) => [m.id, out[i]]));
	}

	get busy() {
		return this.live !== null;
	}
	get last() {
		return this.messages.at(-1);
	}

	/** `quiet`: 화면이 기다리지 않은 응답·챕터처럼 뒤에서 바뀐 것을 받을 때. 목록을 로딩 표시로 바꾸지 않아 스크롤·화면이 그대로다 */
	async load(opts: { quiet?: boolean } = {}) {
		if (!opts.quiet) this.loading = true;
		try {
			const [messages, tasks] = await Promise.all([
				call(commands.getMessages(this.convId, 2000, null), src),
				call(commands.listActiveTasks(), { ...src, silent: true }).catch(() => []),
			]);
			this.messages = messages;
			this.rewriting = tasks.some((t) => t.feature === "rewrite" && t.ownerRef === this.convId);
		} finally {
			this.loading = false;
		}
	}

	/** 받았지만 아직 화면에 붙이지 않은 조각 */
	private pending = "";
	private frame: ReturnType<typeof setTimeout> | 0 = 0;

	private channel() {
		this.stopReveal();
		const ch = new Channel<StreamPayload>();
		ch.onmessage = (p) => {
			if (this.live?.kind === "send") this.live.started = true;
			this.pending += p.chunk;
			this.reveal();
		};
		return ch;
	}

	/** 받은 조각을 한 번에 다 붙이지 않고 짧은 간격마다 나눠 붙인다. Gemini처럼 큰 덩어리 몇 개로 보내는 공급자도 흘러나오듯 보이게 —
	 * 밀린 글이 많을수록 한 번에 많이 붙여서 늦어도 1~2초 안에 따라잡는다 */
	private reveal() {
		if (this.frame) return;
		const step = () => {
			this.frame = 0;
			if (!this.live || !this.pending) return;
			let cut = Math.min(this.pending.length, Math.max(4, Math.ceil(this.pending.length / 15)));
			// 이모지 같은 서로게이트 쌍을 가르지 않게
			const code = this.pending.charCodeAt(cut - 1);
			if (code >= 0xd800 && code <= 0xdbff) cut++;
			this.live.text += this.pending.slice(0, cut);
			this.pending = this.pending.slice(cut);
			if (this.pending) this.frame = setTimeout(step, REVEAL_TICK_MS);
		};
		this.frame = setTimeout(step, REVEAL_TICK_MS);
	}

	private flushPending() {
		if (this.live && this.pending) this.live.text += this.pending;
		this.pending = "";
	}

	private stopReveal() {
		if (this.frame) clearTimeout(this.frame);
		this.frame = 0;
		this.pending = "";
	}

	/** 응답이 끝나면 남은 조각이 마저 흘러나오게 잠깐 기다린다 (늦어도 1.5초 뒤 한 번에) */
	private async drain() {
		const until = Date.now() + 1500;
		while (this.pending && this.live && Date.now() < until) await new Promise((r) => setTimeout(r, 40));
		this.flushPending();
		this.stopReveal();
	}

	/** 응답 뒤 자동 번역·읽기·그림·플러그인 후처리. 자동 재생성이 곧 이 응답을 바꿀 예정이거나 읽씹(빈 메시지)이면 건너뛴다 */
	private runAfterReply(m: Message) {
		const info = (m.meta as { info?: { rewritePending?: unknown; seenOnly?: boolean } } | null)?.info;
		if (info?.rewritePending || info?.seenOnly || !m.content.trim()) return;
		const generated = metaOf(m).info;
		this.suggestedReply = generated?.sceneSuggestion ? { id: m.id, generation: generated.genFinished, content: m.content } : null;
		this.afterDone.add(`${m.id}:${(m.meta as { swipeId?: number } | null)?.swipeId ?? 0}`);
		void afterReply(m, (x) => this.replace(x)).then((x) => x !== m && this.replace(x));
	}

	/** 자동 재생성·지연 답장·선톡처럼 백엔드에서 도착한 응답이 확정되면 후처리를 한 번 돌린다 */
	finishExternalReply() {
		const m = this.last;
		const meta = m?.meta as { swipeId?: number; info?: { rewrite?: unknown; rewritePending?: unknown; seenOnly?: boolean; deliverAt?: number } } | null;
		if (!m || m.role !== "assistant" || meta?.info?.rewritePending || meta?.info?.seenOnly) return;
		if (typeof meta?.info?.deliverAt === "number" && meta.info.deliverAt > Date.now()) return;
		if (this.afterDone.has(`${m.id}:${meta?.swipeId ?? 0}`)) return;
		this.runAfterReply(m);
	}

	/** 백엔드가 고친 메시지를 반영 (번역·그림 등 플러그인 결과) */
	update(m: Message) {
		this.replace(m);
	}

	private replace(m: Message) {
		const i = this.messages.findIndex((x) => x.id === m.id);
		if (i >= 0) this.messages[i] = m;
		else this.messages.push(m);
	}

	/** 보내기. 빈 입력(첨부도 없음)이면 사용자 메시지 없이 새 AI 메시지 (이어 쓰기는 continueLast, 5-E-26).
	 * attachments: 디스크에 저장된 이미지 경로 */
	async send(text: string, attachments: string[] = [], previews: string[] = [], ghost = false, mode: "chat" | "phone" | { callId: string } = "chat", onSpoken?: (text: string) => void) {
		if (this.busy) return;
		this.live = { kind: "send", voiceCall: typeof mode === "object", text: "", userText: text.trim() || undefined, userImages: previews.length ? previews : undefined };
		try {
			const callId = typeof mode === "object" ? mode.callId : null;
			const turn = await operation(["send", this.convId, text, attachments, ghost, callId], key =>
				call(commands.chatSend(this.convId, text, attachments, ghost, callId, key, this.channel()), src));
			await this.drain();
			if (turn.user) this.replace(turn.user);
			if (turn.assistant) {
				this.replace(turn.assistant);
				this.runAfterReply(turn.assistant);
				onSpoken?.(turn.assistant.content);
			}
		} catch {
			// 입력은 응답 실패와 상관없이 저장돼 있을 수 있다
			await this.load({ quiet: true }).catch(() => {});
		} finally {
			this.stopReveal();
			this.live = null;
			void library.refresh(this.convId);
		}
	}

	/** 연결된 폰에서 만나서 이어가기 (M127): 전환을 기록하고 이 대화의 다음 장면을 AI가 쓴다. 같은 요청 키로 다시 부르면 첫 결과를 돌려준다 */
	async meet(from: string) {
		if (this.busy) return;
		this.live = { kind: "send", text: "" };
		try {
			const turn = await operation(["meet", from, this.convId], key =>
				call(commands.timelineTransition(from, this.convId, key, this.channel()), src));
			await this.drain();
			if (turn.assistant) {
				this.replace(turn.assistant);
				this.runAfterReply(turn.assistant);
			}
		} catch {
			await this.load({ quiet: true }).catch(() => {});
		} finally {
			this.stopReveal();
			this.live = null;
			void library.refresh(this.convId);
			void library.refresh(from);
		}
	}

	/** 이어서 응답 받기: 마지막(숨기지 않은) AI 메시지 뒤에 이어 쓴다. 그런 메시지가 없으면 새 AI 메시지 (5-E-26) */
	async continueLast() {
		if (this.busy) return;
		const last = this.last;
		const cont = last?.role === "assistant" && !metaOf(last).hidden ? last : null;
		this.live = cont ? { kind: "continue", text: "", targetId: cont.id, base: cont.content } : { kind: "send", text: "" };
		try {
			const turn = await call(commands.chatContinue(this.convId, this.channel()), src);
			await this.drain();
			if (turn.assistant) {
				this.replace(turn.assistant);
				this.runAfterReply(turn.assistant);
			}
		} catch {
			await this.load({ quiet: true }).catch(() => {});
		} finally {
			this.stopReveal();
			this.live = null;
			void library.refresh(this.convId);
		}
	}

	/** 마지막 AI 메시지 다시 만들기 (swipe: 스와이프로 쌓기, 아니면 스와이프 버리고 교체) */
	async regenerate(swipe: boolean, extra: string | null = null) {
		const last = this.last;
		if (this.busy || !last || last.role !== "assistant") return;
		this.live = { kind: "regenerate", text: "", targetId: last.id };
		try {
			const turn = await call(commands.chatRegenerate(this.convId, swipe, extra, this.channel()), src);
			await this.drain();
			if (turn.assistant) {
				this.replace(turn.assistant);
				this.runAfterReply(turn.assistant);
			}
		} catch {
			/* 토스트로 알림 */
		} finally {
			this.stopReveal();
			this.live = null;
			void library.refresh(this.convId);
		}
	}

	/** 폰 엿보기: 두 사람 메시지를 AI가 이어서 씀 (여러 메시지가 한 번에 저장됨) */
	async peek() {
		if (this.busy) return;
		this.live = { kind: "peek", text: "" };
		try {
			const saved = await call(commands.phonePeek(this.convId, this.channel()), src);
			await this.drain();
			this.messages.push(...saved);
		} catch {
			// 멈췄을 때 받은 데까지 저장됐을 수 있음
			await this.load({ quiet: true }).catch(() => {});
		} finally {
			this.stopReveal();
			this.live = null;
			void library.refresh(this.convId);
		}
	}

	cancel() {
		void call(commands.chatCancel(this.convId), { ...src, silent: true }).catch(() => {});
	}

	private async save(m: Message, content: string, meta: MessageMeta) {
		await call(commands.updateMessage(m.id, content, meta as never), src);
		this.replace({ ...m, content, meta: meta as never, updatedAt: Date.now() });
	}

	/** 지정한 스와이프 번호로 이동 */
	async swipeTo(m: Message, index: number) {
		const meta = metaOf(m);
		const swipes = meta.swipes ?? [];
		if (index < 0 || index >= swipes.length || index === (meta.swipeId ?? 0)) return;
		const s = swipes[index];
		const merged: MessageMeta = { ...meta, ...(s.meta ?? {}), swipes, swipeId: index };
		// AI가 바꾼 변수 몫은 스와이프마다 (5-F-4-4-2): 고른 스와이프에 없으면 지운다 — 백엔드가 앞 몫을 되돌리고 새 몫을 적용
		if (!(s.meta as { varChanges?: unknown } | undefined)?.varChanges) delete (merged as { varChanges?: unknown }).varChanges;
		// AI 메모도 스와이프마다 (M49)
		for (const k of ["memoryNotes", "memoryNotesDropped"] as const) {
			if (!(s.meta as Record<string, unknown> | undefined)?.[k]) delete (merged as Record<string, unknown>)[k];
		}
		await this.save(m, s.content, merged);
		const varsOf = (x: MessageMeta) => JSON.stringify((x as { varChanges?: unknown }).varChanges ?? null);
		if (varsOf(meta) !== varsOf(merged)) void library.refresh(this.convId); // 대화 변수가 바뀌었으니 상태 탭도
	}

	/** 스와이프 이동. 마지막 메시지에서 끝을 넘기면 새로 만든다 */
	async swipe(m: Message, dir: -1 | 1) {
		const meta = metaOf(m);
		const swipes = meta.swipes ?? [];
		const cur = meta.swipeId ?? 0;
		const next = cur + dir;
		if (next < 0) return;
		if (next >= swipes.length) {
			if (m.id === this.last?.id) await this.regenerate(true);
			return;
		}
		await this.swipeTo(m, next);
	}

	async edit(m: Message, content: string) {
		if (content === m.content) return;
		const meta = metaOf(m);
		if (meta.swipes?.length) {
			const swipes = meta.swipes.map((s, i) => (i === (meta.swipeId ?? 0) ? { ...s, content, updatedAt: Date.now() } : s));
			await this.save(m, content, { ...meta, swipes });
		} else {
			await this.save(m, content, meta);
		}
	}

	async setHidden(m: Message, hidden: boolean) {
		const meta = { ...metaOf(m) };
		if (hidden) meta.hidden = true;
		else delete meta.hidden;
		await this.save(m, m.content, meta);
	}

	/** 챕터 시작 표시 (null이면 지움) */
	async setChapter(m: Message, title: string | null) {
		const meta = { ...metaOf(m) };
		if (title?.trim()) meta.chapter = title.trim();
		else delete meta.chapter;
		await this.save(m, m.content, meta);
	}

	/** 사용자 메시지의 화자(말한 페르소나)를 다른 페르소나로 바꾼다 */
	async setMessagePersona(m: Message, personaId: string) {
		const updated = await call(commands.setMessagePersona(m.id, personaId), src);
		this.replace(updated);
		return updated;
	}

	/** 여러 메시지 한 번에 지우기 */
	async removeMany(ids: string[]) {
		if (!ids.length) return 0;
		const n = await call(commands.deleteMessages(ids), src);
		const gone = new Set(ids);
		this.messages = this.messages.filter((x) => !gone.has(x.id));
		void library.refresh(this.convId);
		return n;
	}

	async remove(m: Message) {
		await call(commands.deleteMessage(m.id), src);
		this.messages = this.messages.filter((x) => x.id !== m.id);
		void library.refresh(this.convId);
	}

	async sentPrompt(m: Message) {
		return call(commands.getMessagePrompt(m.id), src);
	}
}
