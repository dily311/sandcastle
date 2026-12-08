// 앱 레이아웃 상태: 왼쪽 사이드바, 모바일(좁은 화면·터치) 여부
// - 데스크톱: 사이드바를 접고 펴며 이 컴퓨터에 기억

import { platform } from "@tauri-apps/plugin-os";

// - 모바일(폭 900px 이하: 휴대폰·좁은 창 — 대화 목록·패널을 겹쳐 열 자리만 있음): 사이드바는 위에 겹쳐 열리는 서랍, 기본은 닫힘
const KEY = "sc.sidebar";
const WIDTH_KEY = "sc.sidebar.width";
export const SIDEBAR_MIN = 180;
export const SIDEBAR_MAX = 480;
const SIDEBAR_DEFAULT = 220;
export const MOBILE_QUERY = "(max-width: 900px)";
/** 휴대폰을 가로로 돌린 화면: 폭은 900px를 넘어도(예: 915×412) 높이가 낮아 패널을 나란히 둘 자리가 없음 */
const PHONE_LANDSCAPE_QUERY = "(max-height: 600px)";
const PLATFORM = platform();

function load() {
	try {
		return localStorage.getItem(KEY) !== "0";
	} catch {
		return true;
	}
}
function loadWidth() {
	try {
		const n = Number(localStorage.getItem(WIDTH_KEY));
		return Number.isFinite(n) && n >= SIDEBAR_MIN && n <= SIDEBAR_MAX ? n : SIDEBAR_DEFAULT;
	} catch {
		return SIDEBAR_DEFAULT;
	}
}
function media(q: string) {
	return typeof window !== "undefined" && typeof window.matchMedia === "function" ? window.matchMedia(q) : null;
}

class Layout {
	private pinned = $state(load());
	/** 데스크톱 사이드바 너비 (끌어서 바꿈, 이 컴퓨터에 기억) */
	sidebarWidth = $state(loadWidth());
	/** 모바일 서랍 열림 */
	drawer = $state(false);
	/** 모바일 스크롤 시 상단 헤더·하단 입력창 자동 숨김 */
	chromeHidden = $state(false);
	/** 휴대폰만 적용 */
	mobile = $state(PLATFORM === "android" || PLATFORM === "ios");
	/** 폭이 좁은 창인가 (창 크기만 봄) */
	private narrowWidth = $state(media(MOBILE_QUERY)?.matches ?? false);
	/** 높이가 낮은 창인가 (휴대폰 가로) */
	private shortHeight = $state(media(PHONE_LANDSCAPE_QUERY)?.matches ?? false);
	/** 마우스 대신 손가락 (hover가 없음) */
	/** 데스크톱 앱인가 (창 크기와 무관). 좁은 창이라 모바일 레이아웃이어도 창 버튼은 데스크톱이면 보여야 한다 */
	readonly desktop = typeof navigator === "undefined" || !/Android|iPhone|iPad|iPod/i.test(navigator.userAgent);
	touch = $state(media("(hover: none)")?.matches ?? false);

	constructor() {
		media(MOBILE_QUERY)?.addEventListener("change", (e) => {
			this.narrowWidth = e.matches;
			this.drawer = false;
		});
		media(PHONE_LANDSCAPE_QUERY)?.addEventListener("change", (e) => {
			this.shortHeight = e.matches;
			this.drawer = false;
		});
		media("(hover: none)")?.addEventListener("change", (e) => (this.touch = e.matches));
	}

	/**
	 * 좁은 배치(사이드바는 서랍, 오른쪽 패널은 화면을 덮는 시트)를 쓸지.
	 * 데스크톱은 창 폭으로만, 휴대폰(mobile)은 가로로 돌려 폭이 넓어져도 높이가 낮으면 계속 좁은 배치.
	 * 태블릿처럼 가로로도 높이가 넉넉한 화면은 데스크톱 배치
	 */
	get narrow() {
		return this.narrowWidth || (this.mobile && this.shortHeight);
	}

	/** 사이드바가 보이는지 (모바일이면 서랍) */
	get sidebar() {
		return this.narrow ? this.drawer : this.pinned;
	}
	toggleSidebar() {
		if (this.narrow) {
			this.drawer = !this.drawer;
			return;
		}
		this.pinned = !this.pinned;
		try {
			localStorage.setItem(KEY, this.pinned ? "1" : "0");
		} catch {
			/* 저장 못 해도 동작 */
		}
	}
	/** 사이드바 너비. save가 true면(끌기를 놓을 때) 기억한다 */
	setSidebarWidth(w: number, save = false) {
		this.sidebarWidth = Math.round(Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, w)));
		if (!save) return;
		try {
			localStorage.setItem(WIDTH_KEY, String(this.sidebarWidth));
		} catch {
			/* 저장 못 해도 동작 */
		}
	}
	closeDrawer() {
		this.drawer = false;
	}
}

export const layout = new Layout();
