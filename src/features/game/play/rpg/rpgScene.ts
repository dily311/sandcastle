// 2D RPG 지도 그리기 (4-C-2-1, pixi.js). 화면 상태는 RpgMap.svelte가 모아 update()로 넘기고, 여기는 그리기만 한다.
// pixi는 이 화면을 열 때만 불러온다 — 이 모듈은 화면 레지스트리가 RPG 화면을 열 때만 import한다.
// CSP에 unsafe-eval이 없어서 Pixi의 셰이더 코드 생성을 eval 없는 구현으로 바꾼다 (위젯과 같음)
import "pixi.js/unsafe-eval";
import * as PIXI from "pixi.js";
import type { Application, Container, Graphics } from "pixi.js";
import type { Cell } from "./layout";

export interface RpgTile {
	id: string;
	name: string;
	cell: Cell;
	here: boolean;
	/** 지금 갈 수 있는 곳 (길이 있고 막히지 않음) */
	reachable: boolean;
}
export interface RpgModel {
	tiles: RpgTile[];
	paths: { from: string; to: string }[];
	/** 플레이어가 있는 장소 */
	at: string | null;
	/** 같은 장소의 인물 (그림이 있으면 말에 그림, 없으면 첫 글자) */
	people: { name: string; image: string | null }[];
	/** 플레이어 그림 (페르소나 프로필) */
	meImage: string | null;
	/** 지도 그림 (뒤에 옅게 깔림) */
	background: string | null;
	/** 명령 처리 중 (누를 수 없음) */
	busy: boolean;
	meLabel: string;
}

type Colors = Record<"accent" | "surface" | "surface2" | "border" | "text" | "muted" | "onAccent", number>;

/** CSS 색(변수·color-mix 포함)을 pixi 색 숫자로: 캔버스에 한 점 칠해 읽는다 */
function resolveColors(host: HTMLElement): Colors {
	const probe = document.createElement("canvas");
	probe.width = probe.height = 1;
	const ctx = probe.getContext("2d", { willReadFrequently: true })!;
	const style = getComputedStyle(host);
	const read = (name: string, fallback: string) => {
		ctx.clearRect(0, 0, 1, 1);
		ctx.fillStyle = fallback;
		ctx.fillStyle = style.getPropertyValue(name).trim() || fallback;
		ctx.fillRect(0, 0, 1, 1);
		const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
		return (r << 16) | (g << 8) | b;
	};
	return {
		accent: read("--accent", "#2f8f8a"),
		surface: read("--surface", "#ffffff"),
		surface2: read("--surface-2", "#f3f3f3"),
		border: read("--border", "#cccccc"),
		text: read("--text", "#111111"),
		muted: read("--text-muted", "#666666"),
		onAccent: read("--text-on-accent", "#ffffff"),
	};
}

const TWEEN_MS = 450;

export class RpgScene {
	private app: Application | null = null;
	private pixi: typeof PIXI | null = null;
	private layer: Container | null = null;
	private token: Container | null = null;
	private host: HTMLElement | null = null;
	private model: RpgModel | null = null;
	private centers = new Map<string, { x: number; y: number }>();
	private destroyed = false;
	private observer: ResizeObserver | null = null;
	private tween: { from: { x: number; y: number }; to: { x: number; y: number }; t: number } | null = null;
	private lastAt: string | null = null;
	/** 그림 주소 → 불러온 텍스처 (실패하면 null — 첫 글자로 그린다) */
	private textures = new Map<string, import("pixi.js").Texture | null>();

	constructor(private onTap: (locationId: string) => void) {}

	async init(host: HTMLElement) {
		const pixi = PIXI;
		const app = new pixi.Application();
		await app.init({ resizeTo: host, backgroundAlpha: 0, antialias: true, autoDensity: true, resolution: window.devicePixelRatio || 1 });
		if (this.destroyed) {
			app.destroy({ removeView: true });
			return;
		}
		this.pixi = pixi;
		this.app = app;
		this.host = host;
		host.appendChild(app.canvas);
		this.layer = new pixi.Container();
		app.stage.addChild(this.layer);
		app.renderer.on("resize", () => this.draw());
		// resizeTo는 창 크기만 본다 — 화면을 바꾸거나 패널을 열어 칸 크기만 바뀌어도 맞춘다
		this.observer = new ResizeObserver(() => this.app?.resize());
		this.observer.observe(host);
		app.ticker.add((tk) => this.step(tk.deltaMS));
		this.draw();
	}

	update(model: RpgModel) {
		this.model = model;
		this.draw();
	}

	destroy() {
		this.destroyed = true;
		this.observer?.disconnect();
		this.app?.destroy({ removeView: true }, { children: true });
		this.app = null;
	}

	/** 그림을 한 번만 불러 두고, 다 불러오면 다시 그린다 (게임 그림 주소가 캔버스에 못 쓰이면 첫 글자 그대로) */
	private texture(url: string | null): import("pixi.js").Texture | null {
		if (!url || !this.pixi) return null;
		if (this.textures.has(url)) return this.textures.get(url) ?? null;
		this.textures.set(url, null);
		void this.pixi.Assets.load(url)
			.then((tex) => {
				this.textures.set(url, tex);
				if (!this.destroyed) this.draw();
			})
			.catch(() => {});
		return null;
	}

	/** 둥근 말: 그림이 있으면 동그랗게 자른 그림, 없으면 색 원 + 글자 */
	private disc(r: number, image: string | null, label: string, fill: number, ring: number, textColor: number): Container {
		const pixi = this.pixi!;
		const c = new pixi.Container();
		const tex = this.texture(image);
		if (tex) {
			const sprite = new pixi.Sprite(tex);
			const scale = (r * 2) / Math.min(tex.width, tex.height);
			sprite.scale.set(scale);
			sprite.anchor.set(0.5, 0.35); // 서 있는 그림은 위쪽(얼굴)이 보이게
			const mask = new pixi.Graphics().circle(0, 0, r).fill(0xffffff);
			sprite.mask = mask;
			c.addChild(mask, sprite, new pixi.Graphics().circle(0, 0, r).stroke({ width: 2, color: ring }));
			return c;
		}
		c.addChild(new pixi.Graphics().circle(0, 0, r).fill(fill).stroke({ width: 2, color: ring }));
		const text = new pixi.Text({ text: label, style: { fontSize: r * 0.85, fill: textColor, fontWeight: "600" } });
		text.anchor.set(0.5);
		c.addChild(text);
		return c;
	}

	private step(ms: number) {
		if (!this.tween || !this.token) return;
		this.tween.t = Math.min(1, this.tween.t + ms / TWEEN_MS);
		const e = 1 - Math.pow(1 - this.tween.t, 3); // 끝에서 천천히
		this.token.position.set(this.tween.from.x + (this.tween.to.x - this.tween.from.x) * e, this.tween.from.y + (this.tween.to.y - this.tween.from.y) * e);
		if (this.tween.t >= 1) this.tween = null;
	}

	private draw() {
		const { app, pixi, layer, model, host } = this;
		if (!app || !pixi || !layer || !model || !host) return;
		const colors = resolveColors(host);
		const previousToken = this.token?.position ? { x: this.token.position.x, y: this.token.position.y } : null;
		layer.removeChildren().forEach((c) => c.destroy({ children: true }));
		this.token = null;
		this.centers.clear();
		if (!model.tiles.length) return;

		// 화면(CSS 픽셀) 크기 — 고해상도 기기에서도 같은 크기로 보이게 (autoDensity)
		const w = app.screen.width;
		const h = app.screen.height;
		const minX = Math.min(...model.tiles.map((t) => t.cell.x));
		const minY = Math.min(...model.tiles.map((t) => t.cell.y));
		const cols = Math.max(...model.tiles.map((t) => t.cell.x)) - minX + 1;
		const rows = Math.max(...model.tiles.map((t) => t.cell.y)) - minY + 1;
		const pad = 24;
		const size = Math.max(56, Math.min(150, (w - pad * 2) / cols, (h - pad * 2) / rows));
		const ox = (w - size * cols) / 2;
		const oy = (h - size * rows) / 2;
		for (const t of model.tiles) {
			this.centers.set(t.id, { x: ox + (t.cell.x - minX + 0.5) * size, y: oy + (t.cell.y - minY + 0.5) * size });
		}

		// 지도 그림: 타일이 놓인 칸 전체를 덮게, 옅게
		const bgTex = this.texture(model.background);
		if (bgTex) {
			const bg = new pixi.Sprite(bgTex);
			const areaW = size * cols + pad * 2;
			const areaH = size * rows + pad * 2;
			const scale = Math.max(areaW / bgTex.width, areaH / bgTex.height);
			bg.scale.set(scale);
			bg.anchor.set(0.5);
			bg.position.set(w / 2, h / 2);
			bg.alpha = 0.35;
			const clip = new pixi.Graphics().roundRect(ox - pad, oy - pad, areaW, areaH, 12).fill(0xffffff);
			bg.mask = clip;
			layer.addChild(clip, bg);
		}

		// 길
		const paths = new pixi.Graphics();
		for (const p of model.paths) {
			const a = this.centers.get(p.from);
			const b = this.centers.get(p.to);
			if (!a || !b) continue;
			paths.moveTo(a.x, a.y).lineTo(b.x, b.y);
		}
		paths.stroke({ width: Math.max(3, size * 0.06), color: colors.border, alpha: 0.9 });
		layer.addChild(paths);

		// 장소 타일
		const tileSize = size * 0.78;
		for (const t of model.tiles) {
			const c = this.centers.get(t.id)!;
			const tile = new pixi.Container();
			tile.position.set(c.x, c.y);
			// 바탕을 먼저 칠해 길이 타일 밑으로 비치지 않게, 지금 있는 곳은 그 위에 강조색을 옅게
			const box: Graphics = new pixi.Graphics().roundRect(-tileSize / 2, -tileSize / 2, tileSize, tileSize, tileSize * 0.16).fill(colors.surface);
			if (t.here) box.roundRect(-tileSize / 2, -tileSize / 2, tileSize, tileSize, tileSize * 0.16).fill({ color: colors.accent, alpha: 0.22 });
			box.roundRect(-tileSize / 2, -tileSize / 2, tileSize, tileSize, tileSize * 0.16).stroke({ width: t.reachable || t.here ? 2.5 : 1.5, color: t.reachable || t.here ? colors.accent : colors.border });
			tile.addChild(box);
			const label = new pixi.Text({
				text: t.name,
				style: { fontFamily: getComputedStyle(host).fontFamily, fontSize: Math.max(11, Math.min(15, size * 0.12)), fill: t.reachable || t.here ? colors.text : colors.muted, align: "center", wordWrap: true, wordWrapWidth: tileSize - 10, breakWords: true },
			});
			label.anchor.set(0.5, 0);
			label.position.set(0, tileSize / 2 - Math.min(tileSize * 0.42, label.height + 8));
			tile.addChild(label);
			if (t.reachable && !model.busy) {
				tile.eventMode = "static";
				tile.cursor = "pointer";
				tile.on("pointertap", () => this.onTap(t.id));
			}
			layer.addChild(tile);
		}

		// 같은 장소의 인물 (플레이어 옆 작은 점)
		const here = model.at ? this.centers.get(model.at) : null;
		if (here) {
			model.people.slice(0, 4).forEach((person, i) => {
				const r = Math.max(9, size * 0.09);
				const npc = this.disc(r, person.image, person.name.slice(0, 1), colors.surface2, colors.muted, colors.text);
				npc.position.set(here.x + (i - (Math.min(model.people.length, 4) - 1) / 2) * r * 2.4, here.y + tileSize * 0.05);
				layer.addChild(npc);
			});

			// 플레이어
			const r = Math.max(12, size * 0.13);
			const token = this.disc(r, model.meImage, model.meLabel, colors.accent, colors.accent, colors.onAccent);
			const target = { x: here.x, y: here.y - tileSize * 0.18 };
			// 장소가 바뀌었으면 이전 자리에서 걸어간다
			if (previousToken && this.lastAt && this.lastAt !== model.at) {
				token.position.set(previousToken.x, previousToken.y);
				this.tween = { from: previousToken, to: target, t: 0 };
			} else {
				token.position.set(target.x, target.y);
			}
			this.token = token;
			layer.addChild(token);
		}
		this.lastAt = model.at;
	}
}
