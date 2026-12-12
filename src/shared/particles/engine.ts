// pixi로 파티클을 그린다. 텍스처 하나를 종류별로 만들어 스프라이트를 돌려 쓴다.
// 화면 맨 뒤 층이라 포인터는 받지 않고, 보이지 않을 때는 멈춘다.
import { Application, Graphics, Sprite, Texture } from "pixi.js";
import type { ConcreteKind } from "./model";
import { spawn, step, type Bounds, type Particle } from "./sim";

type Style = { color: number; tint: (i: number) => number };
const STYLE: Record<ConcreteKind, Style> = {
	rain: { color: 0xbcd4ff, tint: () => 0xbcd4ff },
	snow: { color: 0xffffff, tint: () => 0xffffff },
	petals: { color: 0xffc2d4, tint: (i) => [0xffc2d4, 0xffd9e4, 0xffb0c8][i % 3] },
	leaves: { color: 0xd98a3a, tint: (i) => [0xd98a3a, 0xc2562a, 0xe3b23c][i % 3] },
	fireflies: { color: 0xf4ff8a, tint: () => 0xf4ff8a },
	meteors: { color: 0xffffff, tint: () => 0xffffff },
};

function makeTexture(app: Application, kind: ConcreteKind): Texture {
	const g = new Graphics();
	switch (kind) {
		case "rain":
			g.rect(0, 0, 1.5, 16).fill(0xffffff);
			break;
		case "snow":
			g.circle(3, 3, 3).fill(0xffffff);
			break;
		case "petals":
			g.ellipse(5, 3, 5, 3).fill(0xffffff);
			break;
		case "leaves":
			g.ellipse(6, 4, 6, 4).fill(0xffffff);
			g.rect(6, 3.5, 5, 1).fill(0xffffff);
			break;
		case "fireflies":
			g.circle(8, 8, 8).fill({ color: 0xffffff, alpha: 0.18 });
			g.circle(8, 8, 4.5).fill({ color: 0xffffff, alpha: 0.4 });
			g.circle(8, 8, 2).fill(0xffffff);
			break;
		case "meteors":
			g.rect(0, 0, 90, 2).fill({ color: 0xffffff, alpha: 0.9 });
			g.rect(0, 0, 40, 2).fill(0xffffff);
			break;
	}
	const tex = app.renderer.generateTexture(g);
	g.destroy();
	return tex;
}

export type Field = { destroy(): void; resize(): void };

/** `host` 안에 캔버스를 만들고 `kind` 파티클을 `count`개 돌린다 */
export async function startField(host: HTMLElement, kind: ConcreteKind, count: number, rand: () => number = Math.random): Promise<Field> {
	const app = new Application();
	await app.init({ backgroundAlpha: 0, resizeTo: host, antialias: false, autoDensity: true, resolution: Math.min(window.devicePixelRatio || 1, 2), autoStart: false });
	const canvas = app.canvas as HTMLCanvasElement;
	canvas.style.pointerEvents = "none";
	canvas.style.display = "block";
	host.appendChild(canvas);

	const tex = makeTexture(app, kind);
	const style = STYLE[kind];
	const bounds = (): Bounds => ({ w: app.screen.width, h: app.screen.height });
	const parts: Particle[] = [];
	const sprites: Sprite[] = [];
	for (let i = 0; i < count; i++) {
		const s = new Sprite(tex);
		s.anchor.set(0.5);
		s.tint = style.tint(i);
		app.stage.addChild(s);
		sprites.push(s);
		parts.push(spawn(kind, bounds(), rand));
	}

	const draw = (s: Sprite, p: Particle) => {
		s.x = p.x;
		s.y = p.y;
		s.alpha = p.alpha;
		s.rotation = kind === "rain" ? Math.atan2(p.vx, -p.vy) : kind === "meteors" ? Math.atan2(p.vy, p.vx) + Math.PI : p.rot;
		s.scale.set(p.size);
	};
	const tick = (t: { deltaMS: number }) => {
		const b = bounds();
		const dt = t.deltaMS / 1000;
		for (let i = 0; i < parts.length; i++) {
			parts[i] = step(kind, parts[i], dt, b, rand);
			draw(sprites[i], parts[i]);
		}
	};
	app.ticker.add(tick);

	// 보이지 않을 때(백그라운드 탭·창 최소화)는 멈춘다
	const sync = () => (document.hidden ? app.ticker.stop() : app.ticker.start());
	document.addEventListener("visibilitychange", sync);
	sync();

	return {
		resize: () => app.resize(),
		destroy() {
			document.removeEventListener("visibilitychange", sync);
			app.ticker.remove(tick);
			app.destroy({ removeView: true }, { children: true, texture: true });
		},
	};
}
