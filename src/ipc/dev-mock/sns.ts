// 폰 SNS 가짜 응답 (5-M-2, ADR-040). 새로고침은 정해 둔 게시물을 올린다
import type { SnsComment, SnsCommentInput, SnsPost, SnsPostInput, SnsSource } from "../bindings";

type Args = Record<string, unknown>;
type Handler = (args: Args) => unknown;

const MIN = 60_000;
let seq = 0;
const nid = (p: string) => `${p}${++seq}`;
const posts: SnsPost[] = [];

function post(input: SnsPostInput, id = nid("sp")): SnsPost {
	return {
		id,
		app: input.app,
		ownerKind: input.ownerKind,
		ownerId: input.ownerId,
		authorKind: input.authorKind,
		authorId: input.authorId,
		authorName: input.authorName,
		handle: input.handle,
		caption: input.caption,
		imagePrompt: input.imagePrompt,
		imagePath: input.imagePath,
		location: input.location,
		likes: input.likes,
		liked: input.liked,
		meta: input.meta,
		createdAt: input.createdAt ?? Date.now(),
		updatedAt: Date.now(),
		comments: [],
	};
}
function comment(c: SnsCommentInput, at = Date.now()): SnsComment {
	return { id: nid("sc"), postId: c.postId, authorKind: c.authorKind, authorId: c.authorId, authorName: c.authorName, text: c.text, createdAt: c.createdAt ?? at, updatedAt: at };
}
const base = (ownerKind: string, ownerId: string) => ({ id: null, app: "instagram", ownerKind, ownerId, imagePath: null, location: "", liked: false, meta: null });

const sources: SnsSource[] = [
	{ conversationId: "c119", kind: "phone", title: "Seraphina", characterId: "sera", characterName: "Seraphina" },
	{ conversationId: "c100", kind: "chat", title: "숲에서 깨어남", characterId: "sera", characterName: "Seraphina" },
];

export const snsHandlers: Record<string, Handler> = {
	list_sns_posts: ({ snsApp, ownerKind, ownerId }) => posts.filter((p) => p.app === snsApp && p.ownerKind === ownerKind && p.ownerId === ownerId).sort((a, b) => b.createdAt - a.createdAt),
	list_sns_sources: () => sources,
	sns_preview: ({ exclude }) => {
		const ex = (exclude as string[]) ?? [];
		const used = sources.filter((s) => !ex.includes(s.conversationId));
		const prompt = "You write the Instagram feed that Min sees in this story right now: 10 new posts, as one JSON object and nothing else (no code fences).\n…\n\n[Accounts]\n- Seraphina: A gentle forest guardian.\n- Aria: A knight in training.\n\n[Recent events]\n" + used.map((s) => `[${s.kind === "phone" ? "text messages" : "story scene"} between Min and ${s.characterName}]\nMin: 여기 어디예요??\n${s.characterName}: 제 오두막이에요`).join("\n\n");
		const [rules, rest] = prompt.split("\n…\n");
		const messages = [
			{ role: "system", content: rules, source: "preset" },
			{ role: "system", content: "Eldoria is a quiet forest kingdom.", source: "world_info" },
			{ role: "system", content: rest.split("\n\n[Recent events]")[0].trim(), source: "preset" },
			{ role: "user", content: "[Recent events]" + (rest.split("[Recent events]")[1] ?? "") + "\n\nWrite the feed now.", source: "user_input" },
		];
		return { messages, used, tokens: Math.round(prompt.length / 3), maxTokens: 16000, presetId: "sns" };
	},
	sns_refresh: async ({ ownerKind, ownerId, exclude }) => {
		await new Promise((r) => setTimeout(r, 600));
		const o = base(String(ownerKind), String(ownerId));
		const now = Date.now();
		const made = [
			post({ ...o, authorKind: "character", authorId: "sera", authorName: "Seraphina", handle: "sera.forest", caption: "오늘 딴 약초들 🌿 손님이 와서 차를 한 잔 더 끓였어요 #엘도리아", imagePrompt: "fresh herbs drying on a wooden table in a forest cottage, soft morning light", location: "엘도리아 숲", likes: 42, createdAt: now - 25 * MIN }),
			post({ ...o, authorKind: "extra", authorId: null, authorName: "Forest Cafe", handle: "forest.cafe", caption: "비 오는 날엔 따뜻한 허브티 ☕ 오늘만 1+1", imagePrompt: "a cozy cafe window with rain drops, herbal tea cups", likes: 88, createdAt: now - 95 * MIN }),
			post({ ...o, authorKind: "character", authorId: "aria", authorName: "Aria", handle: "aria_knight", caption: "검술 연습 3시간째… 팔이 안 올라가요 😵", imagePrompt: "a training sword leaning on a stone wall at sunset", likes: 17, createdAt: now - 180 * MIN }),
		];
		posts.unshift(...made);
		const c = comment({ id: null, postId: made[0].id, authorKind: "character", authorId: "aria", authorName: "Aria", text: "저도 차 마시러 갈래요!", createdAt: now - 20 * MIN });
		made[0].comments.push(c as never);
		const ex = (exclude as string[]) ?? [];
		return { posts: made, used: sources.filter((s) => !ex.includes(s.conversationId)) };
	},
	save_sns_post: ({ input }) => {
		const i = input as SnsPostInput;
		const old = i.id ? posts.find((p) => p.id === i.id) : undefined;
		if (old) {
			Object.assign(old, post({ ...i, createdAt: old.createdAt }, old.id), { comments: old.comments });
			return old;
		}
		const p = post(i);
		posts.unshift(p);
		return p;
	},
	delete_sns_post: ({ id }) => {
		const i = posts.findIndex((p) => p.id === id);
		const [p] = i >= 0 ? posts.splice(i, 1) : [];
		return { id: nid("t"), kind: "sns_post", itemId: String(id), label: p?.caption.slice(0, 30) ?? "", deletedAt: Date.now(), rows: 1 + (p?.comments.length ?? 0), files: 0, size: 0 };
	},
	set_sns_post_liked: ({ id, liked }) => {
		const p = posts.find((x) => x.id === id);
		if (!p) throw new Error("게시물 없음");
		if (p.liked !== liked) p.likes = Math.max(0, p.likes + (liked ? 1 : -1));
		p.liked = liked as boolean;
		return p;
	},
	save_sns_comment: ({ input }) => {
		const i = input as SnsCommentInput;
		const p = posts.find((x) => x.id === i.postId);
		const c = comment(i);
		p?.comments.push(c as never);
		return c;
	},
	sns_reply: async ({ postId }) => {
		await new Promise((r) => setTimeout(r, 500));
		const p = posts.find((x) => x.id === postId);
		if (!p) throw new Error("게시물 없음");
		const c = comment({ id: null, postId: p.id, authorKind: p.authorKind, authorId: p.authorId ?? null, authorName: p.authorName, text: "고마워요! 다음에 같이 가요 😊", createdAt: null });
		p.comments.push(c as never);
		return c;
	},
	sns_react: async ({ postId }) => {
		await new Promise((r) => setTimeout(r, 500));
		const p = posts.find((x) => x.id === postId);
		if (!p) throw new Error("게시물 없음");
		p.likes = 12 + (p.liked ? 1 : 0);
		for (const [name, id, text] of [["Seraphina", "sera", "예쁘다! 🌿"], ["Aria", "aria", "나도 데려가요"]] as const) p.comments.push(comment({ id: null, postId: p.id, authorKind: "character", authorId: id, authorName: name, text, createdAt: null }) as never);
		return p;
	},
	delete_sns_comment: ({ id }) => {
		for (const p of posts) p.comments = p.comments.filter((c) => c.id !== id);
		return true;
	},
};
