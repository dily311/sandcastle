import "$/styles/font.css";
import "$shared/ui/base.css";
import { initI18n } from "$lib/utils/i18n";
import { mount } from "svelte";
import AppShell from "$app/AppShell.svelte";
import WindowShell from "$app/windows/WindowShell.svelte";
import { currentWindowKind } from "$app/windows/windowKind";
import { bootstrapWidgetFeatures } from "$lib/features/widgetFeatures.svelte";
import { appSetting } from "$shared/stores/appSetting.svelte";
import { resizeMedia } from "$shared/html/media";
import { logs } from "$shared/stores/log.svelte";
import { layout } from "$app/layout.svelte";
import { watchSystemInsets } from "$app/systemInsets";
import { watchKeepAlive } from "$app/keepAlive";
import { watchAndroidBack } from "$app/androidBack.svelte";
import { commands } from "$shared/ipc/client";
import { initGeneratedDir } from "$shared/ipc/file";

// 입력칸이나 텍스트가 선택된 상태에서는 브라우저/OS 기본 컨텍스트 메뉴(복사·잘라내기·붙여넣기·번역 등)를 허용하고,
// 그 외 빈 화면·UI 크롬에서만 기본 우클릭 메뉴를 막는다 (필요한 곳은 자체 ContextMenu 사용)
document.addEventListener(
	"contextmenu",
	(e) => {
		const target = e.target as Element | null;
		if (target?.closest("input, textarea, [contenteditable='true']")) return;
		if (window.getSelection()?.toString().trim()) return;
		e.preventDefault();
	},
	false,
);

/** Rust setup()의 app.manage()가 모두 끝날 때까지 대기 (모바일 Race Condition 방지) */
async function waitForBackend(timeoutMs = 15_000, intervalMs = 50): Promise<void> {
	// 브라우저 dev-mock 환경에서는 건너뜀
	if (!("__TAURI_INTERNALS__" in window)) return;

	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		try {
			const ready = await commands.isBackendReady();
			if (ready) return;
		} catch {
			// IPC 초기화 직전 일시 오류는 무시하고 재시도
		}
		await new Promise((r) => setTimeout(r, intervalMs));
	}
	logs.error("boot", "백엔드 준비 대기 시간 초과");
}

async function boot() {
	// 브라우저 개발 모드: 가짜 백엔드 (빌드에서는 이 분기가 통째로 빠짐)
	if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
		await import("$ipc/dev-mock/install");
	}

	// i18n 초기화와 백엔드 준비 대기를 병렬 실행 (완료 전까지 boot-splash 유지)
	await Promise.all([initI18n(), waitForBackend(), initGeneratedDir()]);

	void appSetting.load();
	window.addEventListener("message", resizeMedia);
	watchSystemInsets();
	const target = document.getElementById("app")!;
	// 메신저·대화방 창 (5-I, ADR-037): 같은 index.html, 메인 셸 대신 가벼운 창 화면
	const win = currentWindowKind();
	if (win) {
		document.getElementById("boot-splash")?.remove();
		mount(WindowShell, { target, props: { win } });
		return;
	}
	// 메인 셸은 AppShell이 테마·설정·목록 로딩을 마친 뒤 #boot-splash를 한 번에 닫는다 (이중 로딩 방지)
	mount(AppShell, { target });

	// Android: AI 작업이 도는 동안 앱이 얼지 않게 (화면 꺼짐·뒤로 가기)
	if (__IS_TAURI__ && !layout.desktop) {
		watchKeepAlive();
		// 시스템 뒤로 가기 = 앱 안의 앞 화면으로
		watchAndroidBack();
	}
	// 위젯 창 같은 부가 기능은 화면과 따로 띄운다 — 실패해도 앱은 계속. 위젯은 데스크톱 전용이라 Android에서는 시작하지 않음
	if (__IS_TAURI__ && layout.desktop) bootstrapWidgetFeatures().catch((e) => logs.error("feature", String(e)));
}

void boot();
