// 게임 편집기에서 쓰는 기능(capabilities) — 4-B-1.
// 실제로 쓰는 기능 = 템플릿이 허용한 것 AND 게임 설정이 끄지 않은 것 (백엔드 GameDefinition::capabilities와 같은 규칙).
// 꺼진 기능만 쓰는 탭은 편집기에서 숨긴다.

export type CapKey = "choices" | "freeText" | "inventory" | "map" | "aiNarration" | "location" | "time";
export type Caps = Record<CapKey, boolean>;

const KEYS: CapKey[] = ["choices", "freeText", "inventory", "map", "aiNarration", "location", "time"];

/** 템플릿 기본값(없으면 전부 켜짐)과 게임 설정의 끈 것(`settingsJson.capabilities`의 false)으로 실제 값 */
export function effectiveCaps(template: Partial<Caps> | null | undefined, gameOff: Record<string, unknown> | null | undefined): Caps {
	const out = {} as Caps;
	for (const k of KEYS) out[k] = (template?.[k] ?? true) && gameOff?.[k] !== false;
	return out;
}

/** 탭이 기대는 기능. 그 기능이 꺼지면 탭을 숨긴다 (지도 = 장소, 시간·날씨 = 시간, 소지품 = 소지품) */
const TAB_NEEDS: Record<string, CapKey> = { maps: "location", time: "time", weather: "time", items: "inventory" };

export function tabShown(tab: string, caps: Caps): boolean {
	const need = TAB_NEEDS[tab];
	return !need || caps[need];
}
