// 폰 SNS 피드 데이터 (5-M-2-3, ADR-040): 게시물. 대화 기록은 프롬프트에 넣지 않는다 (폰 개편 3단계).
// 화면 상태(열어 둔 계정·쓰기 창)는 화면 쪽에 둔다.
import { untrack } from "svelte";
import { call, commands } from "$shared/ipc/client";
import type { SnsComment, SnsPost, SnsPostInput } from "$ipc/bindings";
import type { Who } from "../phone.svelte";

const src = { source: "sns" };
export type SnsAppId = "instagram" | "x" | "threadic";
/** 지금 만드는 기본 앱 (인스타그램) */
export const SNS_APP: SnsAppId = "instagram";

/** 게시물 meta를 안전하게 객체로 읽는다 */
export function postMeta(p: SnsPost): Record<string, unknown> {
	return p.meta && typeof p.meta === "object" && !Array.isArray(p.meta) ? (p.meta as Record<string, unknown>) : {};
}

/** 피드 주인: 전역 폰 주인, 또는 대화방 폰(host = 그 대화방, 주인은 그 대화방의 페르소나) */
export type FeedOwner = Who & { host?: string | null };

function feedKey(app: string, kind: string, id: string, host?: string | null) {
	return JSON.stringify(host ? [app, "room", host] : [app, kind, id]);
}

/** 올린 사람 (캐릭터·페르소나·커스텀 연락처 또는 곁다리) */
export type Author = { kind: string; id: string | null; name: string };

class SnsFeed {
	app = $state<SnsAppId>("instagram");
	owner = $state<FeedOwner | null>(null);
	posts = $state<SnsPost[]>([]);
	loading = $state(false);
	refreshing = $state(false);
	private loadToken = 0;
	private refreshToken = 0;
	private activeKey = "";
	private inFlightKey = "";
	/** 그리는 중인 게시물 id */
	drawing = $state<Record<string, boolean>>({});

	async load(owner: FeedOwner, app: SnsAppId = "instagram") {
		const host = owner.host ?? null;
		const nextKey = feedKey(app, owner.kind, owner.id, host);
		untrack(() => {
			if (this.activeKey !== nextKey || this.owner?.id !== owner.id || this.owner.kind !== owner.kind) {
				this.owner = { kind: owner.kind, id: owner.id, host };
			}
		});
		// 같은 (앱, 주인) 조회가 이미 진행 중이면 중복 DB 요청을 막는다
		if (this.inFlightKey === nextKey) return;
		const changed = this.activeKey !== nextKey;
		this.activeKey = nextKey;
		this.inFlightKey = nextKey;
		const token = ++this.loadToken;
		// $effect 안에서 호출돼도 내부 $state 읽기/쓰기로 재귀 트리거(effect_update_depth_exceeded)가 발생하지 않도록 untrack 처리
		untrack(() => {
			if (changed) {
				this.app = app;
				this.posts = [];
			}
			this.loading = true;
		});
		try {
			const posts = await call(commands.listSnsPosts(app, owner.kind, owner.id, host), src);
			if (this.loadToken !== token) return;
			this.posts = posts;
		} finally {
			if (this.loadToken === token) {
				this.inFlightKey = "";
				this.loading = false;
			}
		}
	}

	/** 새로고침 (AI 한 번 — 누른 것이 실행 주체). `drawAll`이면 새 게시물 그림을 하나씩 그린다(게시물마다 이미지 요금) */
	async refresh(drawAll = false) {
		const o = this.owner;
		const app = this.app;
		if (!o || this.refreshing) return;
		const key = this.activeKey;
		const token = ++this.refreshToken;
		this.refreshing = true;
		let fresh: SnsPost[] = [];
		try {
			const posts = await call(commands.snsRefresh(app, o.kind, o.id, o.host ?? null), src);
			if (this.refreshToken !== token || this.activeKey !== key) return;
			fresh = posts;
			// 생성 도중 떠났다가 돌아오면 조회 결과가 생성 전이거나 이미 새 글을 포함할 수 있다.
			const ids = new Set(posts.map((p) => p.id));
			this.posts = [...posts, ...this.posts.filter((p) => !ids.has(p.id))];
			if (this.loading) {
				this.inFlightKey = "";
				await this.load(this.owner ?? o, app);
			}
		} finally {
			if (this.refreshToken === token) this.refreshing = false;
		}
		// 하나가 실패하면 나머지는 그리지 않는다 (자동 재시도 없음)
		if (drawAll) for (const p of fresh) if (this.activeKey !== key || (p.imagePrompt.trim() && !(await this.draw(p)))) break;
	}

	/** 그림 설명으로 그 게시물 그림 한 장 (그림 생성, 이미지 요금 1회). 폰 주인 사진첩에도 남는다 */
	async draw(p: SnsPost): Promise<boolean> {
		const o = this.owner;
		if (!o || this.drawing[p.id] || !p.imagePrompt.trim()) return false;
		this.drawing[p.id] = true;
		try {
			const img = await call(commands.generateImageFromPrompt(p.imagePrompt, false, "phone", null, albumOf(o)), src);
			const cur = this.posts.find((x) => x.id === p.id) ?? p;
			await this.save({ ...toInput(cur), imagePath: img.path });
			return true;
		} catch {
			return false;
		} finally {
			delete this.drawing[p.id];
		}
	}

	private put(p: SnsPost) {
		if (feedKey(p.app, p.ownerKind, p.ownerId, p.hostConversationId) !== this.activeKey) return;
		const i = this.posts.findIndex((x) => x.id === p.id);
		if (i >= 0) this.posts[i] = p;
		else this.posts = [p, ...this.posts];
	}

	async like(p: SnsPost) {
		this.put(await call(commands.setSnsPostLiked(p.id, !p.liked), src));
	}
	/** X 재게시 토글 (AI 호출 없음) */
	async toggleRepost(p: SnsPost) {
		const m = postMeta(p);
		const next = !m.reposted;
		const count = Math.max(0, Number(m.reposts ?? 0) + (next ? 1 : -1));
		await this.save({ ...toInput(p), meta: { ...m, reposted: next, reposts: count } });
	}
	/** X 북마크 토글 (AI 호출 없음) */
	async toggleBookmark(p: SnsPost) {
		const m = postMeta(p);
		await this.save({ ...toInput(p), meta: { ...m, bookmarked: !m.bookmarked } });
	}
	async save(input: SnsPostInput) {
		const p = await call(commands.saveSnsPost(input), src);
		this.put(p);
		return p;
	}
	/** 휴지통으로 (되살릴 수 있음) */
	async remove(p: SnsPost) {
		await call(commands.deleteSnsPost(p.id), src);
		this.posts = this.posts.filter((x) => x.id !== p.id);
	}
	async comment(p: SnsPost, author: Author, text: string): Promise<SnsComment> {
		const c = await call(commands.saveSnsComment({ id: null, postId: p.id, authorKind: author.kind, authorId: author.id, authorName: author.name, text, createdAt: null }), src);
		const cur = this.posts.find((x) => x.id === p.id);
		if (cur) cur.comments = [...cur.comments, c];
		return c;
	}
	/** 답글을 기다리는 게시물 id */
	waiting = $state<Record<string, boolean>>({});
	/** 내 댓글에 게시물 주인의 답글 / 스레딕 갱신 (AI 한 번 — 여러 답글을 받을 수 있음) */
	async reply(p: SnsPost) {
		if (this.waiting[p.id]) return;
		this.waiting[p.id] = true;
		try {
			const added = await call(commands.snsReply(p.id), src);
			const cur = this.posts.find((x) => x.id === p.id);
			if (cur && added.length) cur.comments = [...cur.comments, ...added];
		} catch {
			// 알림은 call이 띄움 — 내 댓글은 남아 있다
		} finally {
			delete this.waiting[p.id];
		}
	}
	/** 내 게시물에 연락처의 반응 (AI 한 번 — 올리기가 실행 주체) */
	async react(p: SnsPost) {
		if (this.waiting[p.id]) return;
		this.waiting[p.id] = true;
		try {
			this.put(await call(commands.snsReact(p.id), src));
		} catch {
			// 게시물은 남아 있다
		} finally {
			delete this.waiting[p.id];
		}
	}
	async removeComment(p: SnsPost, c: SnsComment) {
		await call(commands.deleteSnsComment(c.id), src);
		const cur = this.posts.find((x) => x.id === p.id);
		if (cur) cur.comments = cur.comments.filter((x) => x.id !== c.id);
	}
}

/** 피드 주인의 사진첩 키: 전역 폰은 "persona:id", 대화방 폰은 "room:대화방id" (전역 사진첩과 섞이지 않게) */
export const albumOf = (o: FeedOwner) => (o.host ? `room:${o.host}` : `${o.kind}:${o.id}`);

/** 저장된 게시물 → 고칠 입력 */
export function toInput(p: SnsPost): SnsPostInput {
	return {
		id: p.id,
		app: p.app,
		ownerKind: p.ownerKind,
		ownerId: p.ownerId,
		authorKind: p.authorKind,
		authorId: p.authorId ?? null,
		authorName: p.authorName,
		handle: p.handle,
		caption: p.caption,
		imagePrompt: p.imagePrompt,
		imagePath: p.imagePath ?? null,
		location: p.location,
		likes: p.likes,
		liked: p.liked,
		meta: p.meta ?? null,
		createdAt: p.createdAt,
		hostConversationId: p.hostConversationId ?? null,
	};
}

export const snsFeed = new SnsFeed();
