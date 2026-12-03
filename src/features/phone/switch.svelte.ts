// 대화 ↔ 폰 넘나들기 (5-M-6-2, ADR-034 추가 5-M-6).
// 이어진 짝 대화로 넘어간다: 짝이 없으면 한 번 묻고 만들어 잇고(일반 대화 → 같은 캐릭터·대화 페르소나의 폰 대화,
// 폰 대화 → 그 캐릭터의 새 일반 대화), 그사이 일을 AI로 요약해 건넨 뒤(누를 때만, 작업 하나) 그 화면을 연다.
// 요약이 실패해도 넘어간다(연결 글의 최근 메시지는 그대로 건너감).
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { call, commands } from "$shared/ipc/client";
import { confirmAction } from "$shared/stores/confirm.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import { nav } from "$app/nav.svelte";
import { library, type Conversation } from "$features/character/library.svelte";

const src = { source: "phone" };
const tr = (key: string, values?: Record<string, string>) => get(_)(key, values ? { values } : undefined);

type Link = { on?: boolean; id?: string | null };
const linkOf = (c: Conversation | undefined) => ((c?.meta as { phoneLink?: Link } | null)?.phoneLink ?? {}) as Link;

/** 넘어가기 요약 (도착한 쪽 meta.phoneHandoff) */
export type Handoff = { text: string; from: "phone" | "chat"; at: number };
export const handoffOf = (c: Conversation | undefined) => {
	const h = (c?.meta as { phoneHandoff?: Handoff } | null)?.phoneHandoff;
	return h?.text?.trim() ? h : null;
};

/** 서로 가리키는 짝 (옵션이 꺼져 있어도) */
function pairOf(c: Conversation): Conversation | undefined {
	const id = linkOf(c).id;
	const o = id ? library.conversation(id) : undefined;
	return o && linkOf(o).id === c.id ? o : undefined;
}

export function openConversation(c: Conversation) {
	void nav.go(c.mode === "phone" ? { page: "phone", app: "messages", convId: c.id } : { page: "character", charId: c.characterId, convId: c.id });
}

// 도착 첫 응답 (5-M-6-4): AI 제안 단추로 넘어갔을 때만 — 도착한 화면이 세션을 불러온 뒤 한 번 빈 보내기(요금 1회, 사용자 클릭이 실행 주체)
let firstReply: string | null = null;
/** 이 대화가 도착 첫 응답을 받아야 하는가 (한 번만 true) */
export function takeFirstReply(convId: string): boolean {
	if (firstReply !== convId) return false;
	firstReply = null;
	return true;
}

/** 짝 대화로 넘어간다. 넘어간 대화(취소하면 null). `offered`: AI 제안 단추로 넘어감 → 도착한 쪽이 먼저 한 번 응답 */
export async function switchSides(c: Conversation, opts: { offered?: boolean } = {}): Promise<Conversation | null> {
	const toPhone = c.mode !== "phone";
	let other = pairOf(c);
	if (!other) {
		const name = library.character(c.characterId)?.name ?? "";
		// 폰 대화가 이미 있으면 만들지 않고 그것과 잇는다
		const kind = toPhone ? (library.findPhoneConversation(library.convPersonaId(c), c.characterId) ? "linkPhone" : "createPhone") : "createChat";
		const ok = await confirmAction({
			title: tr(`phoneSwitch.${kind}Title`),
			message: tr(`phoneSwitch.${kind}Msg`, { name }),
			confirmLabel: tr(kind === "linkPhone" ? "phoneSwitch.linkConfirm" : "phoneSwitch.createConfirm"),
		});
		if (!ok) return null;
		// 폰 → 대화: 페르소나 폰이면 폰 주인 페르소나로 (캐릭터 폰은 기본 페르소나)
		const ownerPersona = (c.meta as { phone?: unknown } | null)?.phone ? "" : c.personaId;
		const made = toPhone ? await library.phoneConversation(library.convPersonaId(c), c.characterId) : await library.createConversation(c.characterId, ownerPersona);
		const before = linkOf(made).id;
		await call(commands.linkPhoneConversation(c.id, made.id), src);
		if (before) await library.refresh(before);
		other = made;
	} else if (!linkOf(c).on) {
		await call(commands.setPhoneLinkOn(c.id, true), src);
	}
	// 그사이 일 요약 (요금 — 사용자가 누른 넘어가기 한 번에 한 번)
	const t = toasts.show({ tone: "info", message: tr("phoneSwitch.summarizing"), progress: { indeterminate: true }, log: false }, 0);
	try {
		await call(commands.phoneSwitchSummary(c.id), { ...src, silent: true });
	} catch (e) {
		toasts.show({ tone: "warning", message: tr("phoneSwitch.summaryFailed"), detail: e instanceof Error ? e.message : String(e), source: "phone" });
	} finally {
		toasts.dismiss(t);
	}
	await library.refresh(c.id);
	await library.refresh(other.id);
	const target = library.conversation(other.id) ?? other;
	firstReply = opts.offered ? target.id : null;
	openConversation(target);
	return target;
}
