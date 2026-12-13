// 폰 SNS 가짜 응답 (5-M-2, ADR-040). 새로고침은 정해 둔 게시물을 올린다
import type { SnsComment, SnsCommentInput, SnsPost, SnsPostInput } from "../bindings";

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
		hostConversationId: input.hostConversationId ?? null,
		comments: [],
	};
}
function comment(c: SnsCommentInput, at = Date.now()): SnsComment {
	return { id: nid("sc"), postId: c.postId, authorKind: c.authorKind, authorId: c.authorId, authorName: c.authorName, text: c.text, createdAt: c.createdAt ?? at, updatedAt: at };
}
const base = (app: string, ownerKind: string, ownerId: string, hostConversationId: string | null = null) => ({ id: null, app, ownerKind, ownerId, imagePath: null, location: "", liked: false, meta: null, hostConversationId });

export const snsHandlers: Record<string, Handler> = {
	// 폰 데이터 (M48-11): 파일 대화상자가 없으니 개수만
	export_sns_feed: ({ snsApp, ownerKind, ownerId, hostConversationId }) =>
		posts.filter((p) => p.app === snsApp && (hostConversationId ? p.hostConversationId === hostConversationId : !p.hostConversationId && p.ownerKind === ownerKind && p.ownerId === ownerId)).length,
	import_sns_feed: () => 0,
	export_phone_data: () => ({ chats: 0, messages: 0, posts: posts.length, contacts: 0, skipped: 0, prefs: null }),
	import_phone_data: () => ({ chats: 0, messages: 0, posts: 0, contacts: 0, skipped: 0, prefs: null }),
	reset_phone_data: () => [0, 0],
	// 대화방 폰 피드는 host로만 거른다 (주인은 그 대화방의 페르소나)
	list_sns_posts: ({ snsApp, ownerKind, ownerId, hostConversationId }) =>
		posts.filter((p) => p.app === snsApp && (hostConversationId ? p.hostConversationId === hostConversationId : !p.hostConversationId && p.ownerKind === ownerKind && p.ownerId === ownerId)).sort((a, b) => b.createdAt - a.createdAt),
	sns_preview: ({ snsApp }) => {
		const appName = snsApp === "x" ? "X (formerly Twitter) timeline" : snsApp === "threadic" ? "Threadic anonymous bulletin board" : "Instagram feed";
		const prompt = `You write the ${appName} that Min sees in this story right now: 10 new posts, as one JSON object and nothing else (no code fences).\n…\n\n[Accounts]\n- Seraphina: A gentle forest guardian.\n- Aria: A knight in training.`;
		const [rules, rest] = prompt.split("\n…\n");
		const messages = [
			{ role: "system", content: rules, source: "preset" },
			{ role: "system", content: "Eldoria is a quiet forest kingdom.", source: "world_info" },
			{ role: "system", content: rest.trim(), source: "preset" },
			{ role: "user", content: snsApp === "threadic" ? "Write the threads now." : "Write the feed now.", source: "user_input" },
		];
		return { messages, tokens: Math.round(prompt.length / 3), maxTokens: 16000, presetId: "sns" };
	},
	sns_refresh: async ({ snsApp, ownerKind, ownerId, hostConversationId }) => {
		await new Promise((r) => setTimeout(r, 600));
		const app = String(snsApp ?? "instagram");
		const o = base(app, String(ownerKind), String(ownerId), (hostConversationId as string | null) ?? null);
		const now = Date.now();
		let made: SnsPost[];
		if (app === "x") {
			made = [
				post({ ...o, authorKind: "character", authorId: "sera", authorName: "Seraphina", handle: "sera_forest", caption: "비 온 뒤 숲 냄새가 유난히 짙네요. 손님용 허브티도 넉넉히 우려뒀어요 🌿 #엘도리아", imagePrompt: "herbal tea steaming by a rainy forest cottage window", likes: 64, meta: { reposts: 15, reposted: false, views: 1840, bookmarked: false, verified: true }, createdAt: now - 12 * MIN }),
				post({ ...o, authorKind: "character", authorId: "aria", authorName: "Aria", handle: "aria_knight", caption: "오늘 검술 훈련 3시간 실화냐… 팔이 떨려서 물컵도 못 들겠음 @sera_forest 약초 파스 좀 주세요 살려줘", imagePrompt: "", likes: 38, meta: { reposts: 7, reposted: false, views: 920, bookmarked: false, verified: false, quoted: { author: "기사단 공지", handle: "eldoria_knights", text: "우천 시에도 오전 야외 훈련은 정상 진행합니다." } }, createdAt: now - 48 * MIN }),
				post({ ...o, authorKind: "extra", authorId: null, authorName: "엘도리아 날씨봇", handle: "eldoria_weather", caption: "오후 3시 기준 남부 숲 소나기 그침 ☀️ 저녁 기온 14도 예상. 산책하기 좋은 날씨입니다.", imagePrompt: "", likes: 121, meta: { reposts: 44, reposted: false, views: 5400, bookmarked: false, verified: true }, createdAt: now - 110 * MIN }),
			];
			made[0].comments.push(comment({ id: null, postId: made[0].id, authorKind: "character", authorId: "aria", authorName: "Aria", text: "지금 바로 뛰어갑니다 🏃‍♀️", createdAt: now - 8 * MIN }) as never);
		} else if (app === "threadic") {
			made = [
				post({ ...o, authorKind: "extra", authorId: null, authorName: "이름없음", handle: "anon", caption: "아까 엘도리아 숲 입구 쪽 지나가는데 약초 바구니 들고 걷던 사람 봤거든\n분위기 진짜 무슨 동화 속 사람 같더라 혹시 누구인지 아는 레스더 있음?", imagePrompt: "", likes: 18, meta: { board: "잡담", title: "오늘 숲 입구에서 본 사람 아냐", anonymous: true }, createdAt: now - 15 * MIN }),
				post({ ...o, authorKind: "extra", authorId: null, authorName: "이름없음", handle: "anon", caption: "비 오는 날 야외 훈련 강행하는 거 진짜 에바 아니냐\n갑옷 다 젖어서 무거워 죽겠음… 다들 오늘 하루 어땠어?", imagePrompt: "", likes: 27, meta: { board: "속마음", title: "기사단 훈련 너무 빡세서 현타온다", anonymous: true }, createdAt: now - 65 * MIN }),
				post({ ...o, authorKind: "extra", authorId: null, authorName: "이름없음", handle: "anon", caption: "밤마다 오두막 쪽에서 은은한 허브 향이랑 불빛이 보이던데\n거기 길 잃은 여행자들 쉬어가는 곳 맞지? 차 엄청 맛있다는 소문 들음", imagePrompt: "", likes: 11, meta: { board: "일상", title: "남부 숲 오두막 소문 진짜임?", anonymous: true }, createdAt: now - 150 * MIN }),
			];
			made[0].comments.push(comment({ id: null, postId: made[0].id, authorKind: "extra", authorId: null, authorName: "이름없음", text: ">>1 헐 그거 세라피나 아님? 약초 바구니면 백퍼임", createdAt: now - 12 * MIN }) as never);
			made[0].comments.push(comment({ id: null, postId: made[0].id, authorKind: "extra", authorId: null, authorName: "스레주", text: ">>2 오 맞다 그 이름 들어본 적 있어! 인사할걸 괜히 쫄아서 못함ㅋㅋ", createdAt: now - 9 * MIN }) as never);
			made[1].comments.push(comment({ id: null, postId: made[1].id, authorKind: "extra", authorId: null, authorName: "이름없음", text: ">>1 고생한다 진짜… 끝나고 따뜻한 거 먹어", createdAt: now - 55 * MIN }) as never);
		} else {
			made = [
				post({ ...o, authorKind: "character", authorId: "sera", authorName: "Seraphina", handle: "sera.forest", caption: "오늘 딴 약초들 🌿 손님이 와서 차를 한 잔 더 끓였어요 #엘도리아", imagePrompt: "fresh herbs drying on a wooden table in a forest cottage, soft morning light", location: "엘도리아 숲", likes: 42, createdAt: now - 25 * MIN }),
				post({ ...o, authorKind: "extra", authorId: null, authorName: "Forest Cafe", handle: "forest.cafe", caption: "비 오는 날엔 따뜻한 허브티 ☕ 오늘만 1+1", imagePrompt: "a cozy cafe window with rain drops, herbal tea cups", likes: 88, createdAt: now - 95 * MIN }),
				post({ ...o, authorKind: "character", authorId: "aria", authorName: "Aria", handle: "aria_knight", caption: "검술 연습 3시간째… 팔이 안 올라가요 😵", imagePrompt: "a training sword leaning on a stone wall at sunset", likes: 17, createdAt: now - 180 * MIN }),
			];
			const c = comment({ id: null, postId: made[0].id, authorKind: "character", authorId: "aria", authorName: "Aria", text: "저도 차 마시러 갈래요!", createdAt: now - 20 * MIN });
			made[0].comments.push(c as never);
		}
		posts.unshift(...made);
		return made;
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
		const lastRes = p.comments.length + 1;
		const now = Date.now();
		if (p.app === "threadic") {
			const added = [
				comment({ id: null, postId: p.id, authorKind: "extra", authorId: null, authorName: "이름없음", text: `>>${lastRes} 헐 진짜?? 나도 그거 궁금했음ㅋㅋ`, createdAt: now }, now),
				comment({ id: null, postId: p.id, authorKind: "extra", authorId: null, authorName: "스레주", text: `>>${lastRes + 1} 맞음 나도 방금 다시 확인했는데 그대로더라`, createdAt: now + 1 }, now + 1),
				comment({ id: null, postId: p.id, authorKind: "extra", authorId: null, authorName: "이름없음", text: "오 흥미진진하네 계속 갱신 눌러야지", createdAt: now + 2 }, now + 2),
			];
			p.comments.push(...(added as never[]));
			return added;
		}
		const c = comment({ id: null, postId: p.id, authorKind: p.authorKind, authorId: p.authorId ?? null, authorName: p.authorName, text: "고마워요! 다음에 같이 가요 😊", createdAt: now }, now);
		p.comments.push(c as never);
		return [c];
	},
	sns_react: async ({ postId }) => {
		await new Promise((r) => setTimeout(r, 500));
		const p = posts.find((x) => x.id === postId);
		if (!p) throw new Error("게시물 없음");
		p.likes = 12 + (p.liked ? 1 : 0);
		if (p.app === "x") {
			const meta = (p.meta && typeof p.meta === "object" && !Array.isArray(p.meta) ? { ...(p.meta as Record<string, unknown>) } : {}) as Record<string, unknown>;
			meta.reposts = Math.max(Number(meta.reposts ?? 0), 4 + (meta.reposted ? 1 : 0));
			p.meta = meta as SnsPost["meta"];
		}
		if (p.app === "threadic") {
			for (const text of [">>1 오 흥미로운데? 갱신 기대할게", ">>1 나도 비슷한 일 겪은 적 있음ㅋㅋ", ">>2 ㅇㅈ 나도 구경하러 옴"]) {
				p.comments.push(comment({ id: null, postId: p.id, authorKind: "extra", authorId: null, authorName: "이름없음", text, createdAt: null }) as never);
			}
		} else {
			for (const [name, id, text] of [["Seraphina", "sera", "예쁘다! 🌿"], ["Aria", "aria", "나도 데려가요"]] as const) {
				p.comments.push(comment({ id: null, postId: p.id, authorKind: "character", authorId: id, authorName: name, text, createdAt: null }) as never);
			}
		}
		return p;
	},
	delete_sns_comment: ({ id }) => {
		for (const p of posts) p.comments = p.comments.filter((c) => c.id !== id);
		return true;
	},
};
