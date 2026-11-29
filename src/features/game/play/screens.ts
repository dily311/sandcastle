// 게임 화면 레지스트리 (4-B-2, 게임 ADR-016): 화면 id → 플레이 화면 컴포넌트. 쓸 때만 불러온다 (Lazy Initialization).
// 공용(런타임 store·대사 기록·세션 탭·월드 탭)은 play/·runtime/에 두고, 화면마다 다른 것(그리는 방법, 화면 전용 패널 탭)만 여기에 묶는다.
// 템플릿은 기본 화면을 하나 갖는다. 화면 고르기(같은 세션을 다른 화면으로)는 4-B-3.
import type { Component } from "svelte";
import { Palette } from "@lucide/svelte";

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
	load: () => Promise<{ default: Component<PlayScreenProps> }>;
	panelTabs: ScreenPanelTab[];
}

const SCREENS: Record<string, PlayScreen> = {
	"visual-novel": {
		id: "visual-novel",
		load: () => import("./vn/VisualNovelTemplatePlay.svelte"),
		panelTabs: [{ id: "theme", labelKey: "gameUi.panelTheme", icon: Palette as unknown as Component, load: () => import("./vn/VnThemePanel.svelte") }],
	},
	// 대화 화면 (4-C-1-1): 메신저처럼 대사 기록 + 아래 선택지·입력. 지도·시간을 보이지 않음
	chat: {
		id: "chat",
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
