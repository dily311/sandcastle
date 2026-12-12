// 파티클 연출의 순수 규칙: 무엇을 얼마나 띄울지만 정한다 (그리는 일은 engine.ts).
// 날짜·기기 정보는 인자로 받아 테스트할 수 있게 한다.
import type { ParticleChoice_Serialize as ParticleChoice, ParticleKind, ParticleSetting_Serialize as ParticleSetting } from "$ipc/bindings";

export type ConcreteKind = Exclude<ParticleKind, "off" | "season">;
export type Intensity = ParticleChoice["intensity"];

export const KINDS: ParticleKind[] = ["off", "season", "rain", "snow", "petals", "leaves", "fireflies", "meteors"];
export const INTENSITIES: Intensity[] = ["light", "normal", "heavy"];

/** 데스크톱 기준 세기별 개수 */
const BASE_COUNT: Record<ConcreteKind, Record<Intensity, number>> = {
	rain: { light: 60, normal: 120, heavy: 220 },
	snow: { light: 40, normal: 80, heavy: 150 },
	petals: { light: 18, normal: 36, heavy: 70 },
	leaves: { light: 14, normal: 28, heavy: 54 },
	fireflies: { light: 12, normal: 24, heavy: 44 },
	meteors: { light: 2, normal: 4, heavy: 8 },
};

/** 어떤 설정에서도 넘지 않는 개수 */
export const MAX_PARTICLES = 240;
/** Android는 기본값을 낮춘다 */
export const MOBILE_FACTOR = 0.5;

export function defaultChoice(): ParticleChoice {
	return { kind: "off", intensity: "normal" };
}

/** 캐릭터별 값이 있으면 그것, 없으면 기본값 */
export function choiceFor(setting: ParticleSetting | undefined | null, characterId: string | null | undefined): ParticleChoice {
	if (!setting) return defaultChoice();
	return (characterId ? setting.byCharacter?.[characterId] : undefined) ?? setting.default ?? defaultChoice();
}

/** 날짜만 보고 계절 파티클을 고른다 (북반구 기준, 실제 날씨·위치는 쓰지 않음) */
export function seasonKind(date: Date): ConcreteKind {
	const m = date.getMonth() + 1;
	if (m === 3 || m === 4) return "petals";
	if (m === 5 || m === 6) return "fireflies";
	if (m === 7 || m === 8) return "rain";
	if (m === 9 || m === 10 || m === 11) return "leaves";
	return "snow"; // 12·1·2월
}

export type Env = { now: Date; mobile: boolean; reducedMotion: boolean };

export type Plan = { kind: ConcreteKind; count: number };

/** 지금 띄울 것. 끄거나 움직임 줄이기면 null */
export function plan(choice: ParticleChoice, env: Env): Plan | null {
	if (choice.kind === "off" || env.reducedMotion) return null;
	const kind = choice.kind === "season" ? seasonKind(env.now) : choice.kind;
	const base = BASE_COUNT[kind][choice.intensity] ?? BASE_COUNT[kind].normal;
	const scaled = Math.round(base * (env.mobile ? MOBILE_FACTOR : 1));
	return { kind, count: Math.max(1, Math.min(MAX_PARTICLES, scaled)) };
}
