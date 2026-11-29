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
	/** 같은 장소의 인물 이름 */
	people: string[];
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
	private tween: { from: { x: number; y: number }; to: { x: number; y: number }; t: number } | null = null;
	private lastAt: string | null = null;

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
		app.ticker.add((tk) => this.step(tk.deltaMS));
		this.draw();
	}

	update(model: RpgModel) {
		this.model = model;
		this.draw();
	}

	destroy() {
		this.destroyed = true;
		this.app?.destroy({ removeView: true }, { children: true });
		this.app = null;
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
			model.people.slice(0, 4).forEach((name, i) => {
				const npc = new pixi.Container();
				const r = Math.max(9, size * 0.09);
				npc.addChild(new pixi.Graphics().circle(0, 0, r).fill(colors.surface2).stroke({ width: 1.5, color: colors.muted }));
				const initial = new pixi.Text({ text: name.slice(0, 1), style: { fontSize: r, fill: colors.text } });
				initial.anchor.set(0.5);
				npc.addChild(initial);
				npc.position.set(here.x + (i - (Math.min(model.people.length, 4) - 1) / 2) * r * 2.4, here.y + tileSize * 0.05);
				layer.addChild(npc);
			});

			// 플레이어
			const token = new pixi.Container();
			const r = Math.max(12, size * 0.13);
			token.addChild(new pixi.Graphics().circle(0, 0, r).fill(colors.accent).stroke({ width: 2, color: colors.surface }));
			const me = new pixi.Text({ text: model.meLabel, style: { fontSize: r * 0.85, fill: colors.onAccent, fontWeight: "600" } });
			me.anchor.set(0.5);
			token.addChild(me);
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
