// 폰 SNS 피드 데이터 (5-M-2-3, ADR-040): 게시물·넣을 수 있는 대화(칩)·끈 대화.
// 화면 상태(열어 둔 계정·쓰기 창)는 화면 쪽에 둔다. 끈 대화는 폰 주인별로 이 기기에 기억한다.
import { call, commands } from "$shared/ipc/client";
import type { SnsComment, SnsPost, SnsPostInput, SnsSource } from "$ipc/bindings";
import type { Who } from "../phone.svelte";

const src = { source: "sns" };
/** 지금 만드는 앱 (다른 SNS는 슬롯·스킨을 더해 같은 저장소를 씀) */
export const SNS_APP = "instagram";
const EXCLUDE_KEY = "sc-sns-exclude";

function loadExclude(): Record<string, string[]> {
	try {
		return JSON.parse(localStorage.getItem(EXCLUDE_KEY) ?? "{}") as Record<string, string[]>;
	} catch {
		return {};
	}
}

/** 올린 사람 (캐릭터·페르소나 또는 곁다리) */
export type Author = { kind: string; id: string | null; name: string };

class SnsFeed {
	owner = $state<Who | null>(null);
	posts = $state<SnsPost[]>([]);
	sources = $state<SnsSource[]>([]);
	/** 마지막 새로고침에 실제로 넣은 대화 id (새로고침 전에는 null) */
	used = $state<string[] | null>(null);
	loading = $state(false);
	refreshing = $state(false);
	private excludeAll = $state<Record<string, string[]>>(loadExclude());

	private get key() {
		return this.owner ? `${this.owner.kind}:${this.owner.id}` : "";
	}
	get exclude(): string[] {
		return this.excludeAll[this.key] ?? [];
	}
	toggleSource(convId: string) {
		const cur = this.exclude;
		const next = cur.includes(convId) ? cur.filter((x) => x !== convId) : [...cur, convId];
		this.excludeAll = { ...this.excludeAll, [this.key]: next };
		localStorage.setItem(EXCLUDE_KEY, JSON.stringify(this.excludeAll));
	}

	async load(owner: Who) {
		this.owner = owner;
		this.used = null;
		this.loading = true;
		try {
			const [posts, sources] = await Promise.all([call(commands.listSnsPosts(SNS_APP, owner.kind, owner.id), src), call(commands.listSnsSources(owner.kind, owner.id), src)]);
			if (this.owner !== owner) return;
			this.posts = posts;
			this.sources = sources;
		} finally {
			this.loading = false;
		}
	}

	/** 새로고침 (AI 한 번 — 누른 것이 실행 주체) */
	async refresh() {
		const o = this.owner;
		if (!o || this.refreshing) return;
		this.refreshing = true;
		try {
			const r = await call(commands.snsRefresh(SNS_APP, o.kind, o.id, this.exclude), src);
			if (this.owner !== o) return;
			this.posts = [...r.posts, ...this.posts];
			this.used = r.used.map((s) => s.conversationId);
		} finally {
			this.refreshing = false;
		}
	}

	private put(p: SnsPost) {
		const i = this.posts.findIndex((x) => x.id === p.id);
		if (i >= 0) this.posts[i] = p;
		else this.posts = [p, ...this.posts];
	}

	async like(p: SnsPost) {
		this.put(await call(commands.setSnsPostLiked(p.id, !p.liked), src));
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
	async removeComment(p: SnsPost, c: SnsComment) {
		await call(commands.deleteSnsComment(c.id), src);
		const cur = this.posts.find((x) => x.id === p.id);
		if (cur) cur.comments = cur.comments.filter((x) => x.id !== c.id);
	}
}

export const snsFeed = new SnsFeed();
