// 게임 화면 레지스트리 (4-B-2, 게임 ADR-016): 화면 id → 플레이 화면 컴포넌트. 쓸 때만 불러온다 (Lazy Initialization).
// 공용(런타임 store·대사 기록·세션 탭·월드 탭)은 play/·runtime/에 두고, 화면마다 다른 것(그리는 방법, 화면 전용 패널 탭)만 여기에 묶는다.
// 템플릿(규칙: 엔진이 무엇을 허용하나)은 기본 화면을 하나 갖는다. 플레이마다 다른 화면을 고를 수 있다 (4-B-3):
// 고른 화면은 세션 옵션에만 저장하고 게임 데이터·진행 상태는 그대로라서, 같은 세션을 어느 화면으로 열어도 진행이 같다.
import type { Component } from "svelte";
import { Palette } from "@lucide/svelte";
import type { Caps, CapKey } from "../editor/editorCaps";

export interface PlayScreenProps {
	gameId: string;
	sessionId: string;
}

/** 화면 전용 오른쪽 패널 탭 (예: 비주얼노벨 테마) */
export interface ScreenPanelTab {
	id: string;
	/** locales 키 */
	labelKey: string;
	/** 패널 탭 아이콘 (PanelTab.icon과 같은 모양) */
	icon: Component;
	load: () => Promise<{ default: Component }>;
}

export interface PlayScreen {
	id: string;
	/** locales 키 (화면 고르기에 보이는 이름) */
	labelKey: string;
	/** 이 화면이 그릴 수 있는 기능. 게임이 쓰는 기능을 모두 그릴 수 있어야 고를 수 있다 */
	supports: CapKey[];
	load: () => Promise<{ default: Component<PlayScreenProps> }>;
	panelTabs: ScreenPanelTab[];
}

const SCREENS: Record<string, PlayScreen> = {
	"visual-novel": {
		id: "visual-novel",
		labelKey: "gameUi.screenVisualNovel",
		supports: ["choices", "freeText", "inventory", "map", "aiNarration", "location", "time"],
		load: () => import("./vn/VisualNovelTemplatePlay.svelte"),
		panelTabs: [{ id: "theme", labelKey: "gameUi.panelTheme", icon: Palette as unknown as Component, load: () => import("./vn/VnThemePanel.svelte") }],
	},
	// 2D RPG 화면 (4-C-2-1): 위 pixi 지도 + 아래 대화 화면. 모든 기능을 그려 어느 게임이든 고를 수 있다
	rpg: {
		id: "rpg",
		labelKey: "gameUi.screenRpg",
		supports: ["choices", "freeText", "inventory", "map", "aiNarration", "location", "time"],
		load: () => import("./rpg/RpgTemplatePlay.svelte"),
		panelTabs: [],
	},
	// 대화 화면 (4-C-1-1): 메신저처럼 대사 기록 + 아래 선택지·입력. 지도·시간을 보이지 않음
	chat: {
		id: "chat",
		labelKey: "gameUi.screenChat",
		supports: ["choices", "freeText", "inventory", "aiNarration"],
		load: () => import("./chat/ChatTemplatePlay.svelte"),
		panelTabs: [],
	},
};

/** 화면이 없는(옛·알 수 없는) 템플릿이 쓰는 화면 */
export const DEFAULT_SCREEN = "visual-novel";

/** 템플릿 → 기본 화면 */
const TEMPLATE_SCREEN: Record<string, string> = {
	"dating-sim": "visual-novel",
	dialogue: "chat",
};

export function screenById(id: string | null | undefined): PlayScreen {
	return (id && SCREENS[id]) || SCREENS[DEFAULT_SCREEN];
}

/** 이 템플릿의 기본 화면 */
export function screenForTemplate(templateId: string | null | undefined): PlayScreen {
	return screenById(templateId ? TEMPLATE_SCREEN[templateId] : null);
}

/** 이 화면이 게임이 쓰는 기능을 모두 그릴 수 있나 */
export function screenFits(screen: PlayScreen, caps: Caps): boolean {
	return (Object.keys(caps) as CapKey[]).every((k) => !caps[k] || screen.supports.includes(k));
}

/** 이 게임을 그릴 수 있는 화면들 (고르기 목록) */
export function screensFor(caps: Caps): PlayScreen[] {
	return Object.values(SCREENS).filter((s) => screenFits(s, caps));
}

/** 이 플레이에 쓸 화면: 고른 화면이 이 게임을 그릴 수 있으면 그것, 아니면 템플릿의 기본 화면 */
export function screenForSession(chosen: string | null | undefined, templateId: string | null | undefined, caps: Caps): PlayScreen {
	const picked = chosen ? SCREENS[chosen] : undefined;
	return picked && screenFits(picked, caps) ? picked : screenForTemplate(templateId);
}
