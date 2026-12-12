// 코어 플러그인의 AI 도구 (번역 · 음성 읽기 · 이미지 생성) 화면 쪽.
// - 설정: pluginSetting (백엔드 plugin-setting 저장소)
// - 메시지에 붙는 결과는 백엔드가 meta에 저장하고, 여기서는 고쳐진 메시지를 돌려준다
// - 새 AI 답변이 오면 afterReply가 자동 번역·자동 읽기를 한다 (설정에서 켰을 때)
import type { Message_Serialize as Message, PluginSetting } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { onEvent } from "$shared/ipc/events";
import { fileSrc } from "$shared/ipc/file";
import { plugins } from "./plugins.svelte";

const src = { source: "plugins" };

class PluginSettingStore {
	value = $state<PluginSetting | null>(null);
	private listening = false;

	async load() {
		this.value = await call(commands.getPluginSetting(), { ...src, silent: true }).catch(() => null);
		if (!this.listening) {
			this.listening = true;
			void onEvent<PluginSetting>("plugin_setting::changed", (v) => (this.value = v));
		}
	}

	async save(next: PluginSetting) {
		this.value = next;
		this.value = await call(commands.updatePluginSetting(next), src);
	}
}

export const pluginSetting = new PluginSettingStore();

/** 메시지 meta의 번역 (원문이 그대로일 때만 유효) */
export function translationOf(m: Message): { lang: string; text: string } | null {
	const t = (m.meta as { translation?: { lang: string; text: string; source: string } } | null)?.translation;
	return t && t.source === m.content && t.text ? { lang: t.lang, text: t.text } : null;
}

/** 메시지에 그린 그림들 */
export function generatedImagesOf(m: Message): { path: string; prompt: string }[] {
	const list = (m.meta as { generatedImages?: { path: string; prompt: string }[] } | null)?.generatedImages;
	return Array.isArray(list) ? list : [];
}

/** auto: 자동 번역 설정으로 부른 것 (실행 기록에 "자동"으로 남는다) */
export async function translateMessage(m: Message, auto = false): Promise<Message> {
	return call(commands.translateMessage(m.id, auto), src);
}

/** 입력창: 보내기 전에 입력 언어로 번역 */
export async function translateInput(text: string): Promise<string> {
	return call(commands.translateText(text, pluginSetting.value?.translate?.inputLang ?? null, false), src);
}

export async function drawMessage(m: Message): Promise<Message> {
	return call(commands.generateMessageImage(m.id), src);
}

/** 글(게임 대사 등)로 그림 만들기. 채팅 AI가 장면 프롬프트로 다듬는다 */
export async function drawText(text: string, source: "game" | "manual" = "game") {
	return call(commands.generateImageFromPrompt(text, true, source, null, null), src);
}

/** 글 번역. 공용 번역 캐시에 저장돼 같은 문장은 다시 요금을 내지 않는다 (게임 대사 줄 등) */
export async function translateText(text: string): Promise<string> {
	return call(commands.translateText(text, null, false), src);
}

/** 이미 번역해 둔 문장만 꺼낸다 (AI 호출 없음). 원문 → 번역문 */
export async function cachedTranslations(texts: string[]): Promise<Record<string, string>> {
	const uniq = [...new Set(texts.filter((t) => t.trim()))];
	if (!uniq.length || !plugins.on("translate")) return {};
	const got = await call(commands.getCachedTranslations(uniq, null), { ...src, silent: true }).catch(() => [] as (string | null)[]);
	const out: Record<string, string> = {};
	uniq.forEach((t, i) => {
		if (got[i]) out[t] = got[i] as string;
	});
	return out;
}

// ---- 음성: 한 번에 하나만 재생 (명시적 상태 머신 + 세대 토큰으로 A→B 전환 경합 방지) ----
type SpeechMachine =
	| { status: "idle" }
	| { status: "loading"; messageId: string; token: number }
	| { status: "playing"; messageId: string; token: number; audio: HTMLAudioElement };

let speechToken = 0;
let speechState = $state<SpeechMachine>({ status: "idle" });

/** 화면 호환 읽기 전용 뷰 (messageId / loading) */
export const speech = {
	get messageId(): string | null {
		return speechState.status === "idle" ? null : speechState.messageId;
	},
	get loading(): boolean {
		return speechState.status === "loading";
	},
};

export function stopSpeaking() {
	speechToken++;
	if (speechState.status === "playing") {
		speechState.audio.onended = null;
		speechState.audio.onerror = null;
		speechState.audio.pause();
	}
	speechState = { status: "idle" };
}

/** auto: 자동 읽기 설정으로 부른 것 */
/** cachedOnly: 이미 만든 음성만 (읽기 화면 — 새로 만들지 않음) */
export async function speak(m: { id: string; content: string }, text = m.content, auto = false, cachedOnly = false): Promise<boolean | undefined> {
	if (speechState.status !== "idle" && speechState.messageId === m.id) return void stopSpeaking();
	stopSpeaking();
	const token = ++speechToken;
	speechState = { status: "loading", messageId: m.id, token };
	try {
		// 만든 음성만 틀 때는 없어도 오류 알림을 띄우지 않는다 (부른 쪽이 안내)
		const path = await call(commands.speakText(text, auto, cachedOnly), cachedOnly ? { ...src, silent: true } : src);
		if (speechToken !== token) return; // 기다리는 동안 다른 걸 눌렀거나 멈췄음
		const audio = new Audio(fileSrc(path) ?? "");
		audio.onended = () => speechToken === token && stopSpeaking();
		audio.onerror = () => speechToken === token && stopSpeaking();
		speechState = { status: "playing", messageId: m.id, token, audio };
		await audio.play();
		return true;
	} catch {
		if (speechToken === token) stopSpeaking();
		return false;
	}
}

// 이미 만든 음성이 있는 글 (대사에 아이콘을 달기 위함). 만들어질 때마다 voiceVersion이 오른다
const voiceReady = new Set<string>();
let voiceVer = $state(0);
export const voices = {
	get version(): number {
		return voiceVer;
	},
};

/** 이 글의 음성이 이미 만들어져 있는가 (만들지 않고 캐시만 본다) */
export async function hasSpeech(text: string): Promise<boolean> {
	const t = text.trim();
	if (!t) return false;
	if (voiceReady.has(t)) return true;
	try {
		const [ok] = await call(commands.hasCachedSpeech([t]), { ...src, silent: true });
		if (ok) voiceReady.add(t);
		return !!ok;
	} catch {
		return false;
	}
}

/**
 * 글들을 음성으로 미리 만들어 둔다 (재생하지 않음, 같은 글·설정이면 캐시라 요금 없음).
 * 돌려주는 값: 만든 개수 (일부가 실패하면 그만큼 빠짐)
 */
export async function generateSpeech(texts: string[]): Promise<number> {
	// (함수 아래에서 만든 글은 voiceReady에 넣는다)
	let done = 0;
	for (const t of new Set(texts.map((x) => x.trim()).filter(Boolean))) {
		try {
			await call(commands.speakText(t, false, false), src);
			voiceReady.add(t);
			voiceVer++;
			done++;
		} catch {
			// 하나가 실패해도 나머지는 계속 (알림은 call이 띄움)
		}
	}
	return done;
}

/**
 * 새 AI 답변이 저장된 뒤 (대화·폰 공통). 자동 번역이 켜져 있으면 번역해 고쳐진 메시지를 돌려주고,
 * 자동 읽기가 켜져 있으면 읽기 시작한다 (번역이 있으면 번역문을 읽는다).
 */
/** 이미지 자동 생성: 응답에 붙은 그림 프롬프트로 그린다 (실행 기록에 "자동") */
export async function autoImage(m: Message): Promise<Message> {
	return call(commands.generateAutoImage(m.id), src);
}

/** 응답 저장 뒤 먼저 도는 훅 (커뮤니티 플러그인의 후처리 — 켜져 있을 때만 등록됨). 번역·읽기는 고친 글로 */
type ReplyHook = (m: Message) => Promise<Message>;
const replyHooks = new Set<ReplyHook>();
export function addReplyHook(h: ReplyHook): () => void {
	replyHooks.add(h);
	return () => void replyHooks.delete(h);
}

export async function afterReply(m: Message, onupdate?: (m: Message) => void): Promise<Message> {
	if (!pluginSetting.value) await pluginSetting.load();
	const s = pluginSetting.value;
	let out = m;
	for (const h of replyHooks) {
		const before = out;
		out = await h(out).catch(() => before);
		if (out !== before) onupdate?.(out);
	}
	if (s && plugins.on("translate") && s.translate?.autoTranslate) {
		out = await translateMessage(m, true).catch(() => m);
	}
	// 그림은 오래 걸리므로 기다리지 않고, 다 되면 onupdate로 알린다
	const autoPrompt = (out.meta as { autoImagePrompt?: string } | null)?.autoImagePrompt;
	if (s && plugins.on("imagegen") && s.imageGen?.autoGenerate && autoPrompt && onupdate) {
		void autoImage(out).then(onupdate, () => {});
	}
	if (s && plugins.on("tts") && s.tts?.autoRead && !(m.meta as { info?: { voiceCall?: boolean } } | null)?.info?.voiceCall) {
		void speak(out, translationOf(out)?.text ?? out.content, true);
	}
	return out;
}
