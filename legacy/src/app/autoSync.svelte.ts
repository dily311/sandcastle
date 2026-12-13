// 자동 동기화 (CLAUDE.md 2-C-2, ADR-011). 기본 꺼짐.
// 동기화 플러그인 + 설정 > 동기화의 "자동 동기화" + 저장소(폴더 또는 구글 드라이브)가 모두 있을 때만 타이머를 만든다.
// 앱을 켜고 조금 뒤 한 번, 그 뒤 정한 간격마다. 권한이 취소된 상태에서 화면이 열려 있으면 한 번 다시 권한을 묻는다 (1-J-3).
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { call, commands } from "$shared/ipc/client";
import { plugins } from "$shared/stores/plugins.svelte";
import { pluginSetting } from "$shared/stores/aiTools.svelte";
import { logs } from "$shared/stores/log.svelte";
import { layout } from "./layout.svelte";
import { hasNativeDrive, NativeDriveError, runWithDriveAuth, unmetered } from "./androidDrive";

const t = (k: string, values?: Record<string, string | number>) => get(_)(k, values ? { values } : undefined);

const FIRST_DELAY_MS = 20_000;
const phone = () => !layout.desktop && hasNativeDrive();

/** 자동 동기화 명시적 상태 머신 (세대 epoch로 설정 변경·중단 중 중복 타이머 루프 생성을 원천 차단) */
type AutoSyncState =
	| { status: "stopped" }
	| { status: "waiting"; key: string; intervalMs: number; timer: ReturnType<typeof setTimeout>; epoch: number }
	| { status: "syncing"; key: string; intervalMs: number; epoch: number };

let state: AutoSyncState = { status: "stopped" };
let epoch = 0;
let consentDeclinedInSession = false;

function stop() {
	epoch++;
	if (state.status === "waiting") clearTimeout(state.timer);
	state = { status: "stopped" };
}

async function runOnce() {
	try {
		const isDrive = phone() || pluginSetting.value?.sync?.target === "drive";
		if (phone() && pluginSetting.value?.sync?.wifiOnly && !unmetered()) {
			logs.info("sync", t("appMisc.autoSyncSkippedWifi"));
			return;
		}
		const canPrompt = typeof document !== "undefined" && document.visibilityState === "visible" && !consentDeclinedInSession;
		const r = await runWithDriveAuth(
			isDrive,
			() => call(commands.syncNow(true), { source: "sync", silent: true }),
			{ allowConsent: canPrompt },
		);
		consentDeclinedInSession = false;
		const merged = r.merged.length;
		if (merged || r.filesDown || r.filesUp) {
			logs.info("sync", t("appMisc.autoSyncMerged", { count: merged, down: r.filesDown, up: r.filesUp }));
		}
	} catch (e) {
		if (e instanceof NativeDriveError && e.code === "cancelled") {
			consentDeclinedInSession = true;
		}
		logs.warn("sync", t("appMisc.autoSyncFailed", { reason: String((e as { message?: string })?.message ?? e) }));
	}
}

function schedule(key: string, delay: number, intervalMs: number, myEpoch: number) {
	const timer = setTimeout(async () => {
		if (epoch !== myEpoch) return;
		state = { status: "syncing", key, intervalMs, epoch: myEpoch };
		await runOnce();
		if (epoch !== myEpoch) return;
		schedule(key, intervalMs, intervalMs, myEpoch);
	}, delay);
	state = { status: "waiting", key, intervalMs, timer, epoch: myEpoch };
}

/** AppShell이 한 번 부른다. 꺼져 있으면 설정도 읽지 않는다 */
export function watchAutoSync() {
	$effect.root(() => {
		$effect(() => {
			if (!(layout.desktop || phone()) || !plugins.loaded || !plugins.on("sync")) return stop();
			if (!pluginSetting.value) {
				void pluginSetting.load();
				return;
			}
			const s = pluginSetting.value.sync;
			if (!s?.auto || (s.target !== "drive" && (phone() || !s.folder))) return stop();
			const minutes = Math.max(5, s.intervalMinutes || 30);
			const next = `${s.target}|${s.folder}|${minutes}`;
			if (state.status !== "stopped" && state.key === next) return;
			stop();
			const myEpoch = ++epoch;
			schedule(next, FIRST_DELAY_MS, minutes * 60_000, myEpoch);
		});
	});
}
