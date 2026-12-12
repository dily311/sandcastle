// 파티클 한 개의 움직임 (화면 크기 안에서 위치만 갱신). pixi를 몰라서 테스트할 수 있다.
import type { ConcreteKind } from "./model";

export type Particle = {
	x: number;
	y: number;
	vx: number;
	vy: number;
	/** 크기 배율 (0.5~1.5) */
	size: number;
	/** 흔들림·깜빡임 위상 */
	phase: number;
	rot: number;
	vrot: number;
	alpha: number;
	/** 반딧불·별똥별의 남은 수명(초), 나머지는 쓰지 않음 */
	life: number;
};

export type Bounds = { w: number; h: number };
export type Rand = () => number;

const range = (r: Rand, a: number, b: number) => a + r() * (b - a);

/** 처음 뿌릴 때는 화면 어디든, 다시 뿌릴 때(respawn)는 들어오는 가장자리에서 */
export function spawn(kind: ConcreteKind, b: Bounds, r: Rand, respawn = false): Particle {
	const p: Particle = { x: range(r, 0, b.w), y: range(r, 0, b.h), vx: 0, vy: 0, size: range(r, 0.5, 1.5), phase: range(r, 0, Math.PI * 2), rot: 0, vrot: 0, alpha: 1, life: 0 };
	switch (kind) {
		case "rain":
			p.vy = range(r, 700, 1000) * p.size;
			p.vx = -120 * p.size;
			p.alpha = range(r, 0.25, 0.55);
			if (respawn) p.y = -20;
			break;
		case "snow":
			p.vy = range(r, 30, 70) * p.size;
			p.vx = range(r, -10, 10);
			p.alpha = range(r, 0.5, 0.9);
			if (respawn) p.y = -10;
			break;
		case "petals":
		case "leaves":
			p.vy = range(r, 25, 60);
			p.vx = range(r, 10, 40);
			p.rot = range(r, 0, Math.PI * 2);
			p.vrot = range(r, -1.5, 1.5);
			p.alpha = range(r, 0.6, 0.95);
			if (respawn) p.y = -20;
			break;
		case "fireflies":
			p.vx = range(r, -12, 12);
			p.vy = range(r, -12, 12);
			p.alpha = 0;
			p.life = range(r, 4, 9);
			break;
		case "meteors": {
			// 오른쪽 위에서 왼쪽 아래로 빠르게. 처음엔 대기 시간을 두어 한꺼번에 쏟아지지 않게
			p.x = range(r, b.w * 0.3, b.w * 1.1);
			p.y = range(r, -60, b.h * 0.3);
			p.vx = -range(r, 500, 800);
			p.vy = range(r, 250, 450);
			p.alpha = 0;
			p.life = respawn ? range(r, 2, 7) : range(r, 0, 7);
			break;
		}
	}
	return p;
}

/** dt(초)만큼 움직인다. 화면을 벗어나거나 수명이 끝나면 다시 뿌린다 */
export function step(kind: ConcreteKind, p: Particle, dt: number, b: Bounds, r: Rand): Particle {
	const d = Math.min(dt, 0.1); // 탭이 멈췄다 돌아와도 한 번에 튀지 않게
	p.phase += d;
	switch (kind) {
		case "rain":
			p.x += p.vx * d;
			p.y += p.vy * d;
			break;
		case "snow":
			p.x += (p.vx + Math.sin(p.phase * 1.3) * 18) * d;
			p.y += p.vy * d;
			break;
		case "petals":
		case "leaves":
			p.x += (p.vx + Math.sin(p.phase * 1.1) * 25) * d;
			p.y += p.vy * d;
			p.rot += p.vrot * d;
			break;
		case "fireflies":
			p.x += (p.vx + Math.sin(p.phase * 0.9) * 8) * d;
			p.y += (p.vy + Math.cos(p.phase * 0.7) * 8) * d;
			p.life -= d;
			// 켜졌다 꺼졌다 (수명 양 끝에서 0, 가운데서 최대)
			p.alpha = Math.max(0, Math.sin(Math.min(1, Math.max(0, p.life / 9)) * Math.PI)) * 0.9;
			if (p.life <= 0) return spawn(kind, b, r);
			return p;
		case "meteors":
			if (p.life > 0) {
				p.life -= d;
				p.alpha = 0;
				return p;
			}
			p.x += p.vx * d;
			p.y += p.vy * d;
			p.alpha = 0.9;
			if (p.x < -120 || p.y > b.h + 120) return spawn(kind, b, r, true);
			return p;
	}
	if (p.y > b.h + 30 || p.x < -30 || p.x > b.w + 30) {
		const n = spawn(kind, b, r, true);
		// 옆으로 나갔다면 위쪽 어디서든 다시 들어오게 가로만 새로 뽑는다
		return n;
	}
	return p;
}
