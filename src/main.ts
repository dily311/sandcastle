import "@fontsource/diphylleia/400.css";
import "@fontsource/gowun-batang/400.css";
import "@fontsource/gowun-batang/700.css";
import "@fontsource/hahmlet/400.css";
import "@fontsource/hahmlet/700.css";
import "@fontsource/ibm-plex-sans-kr/400.css";
import "@fontsource/ibm-plex-sans-kr/500.css";
import "@fontsource/ibm-plex-sans-kr/600.css";
import "@fontsource/ibm-plex-sans-kr/700.css";
import "@fontsource/orbit/400.css";
import "@fontsource/song-myung/400.css";
import "pretendard/dist/web/variable/pretendardvariable.css";
import "./styles/tokens.css";
import "./styles/base.css";
import { isTauri } from "@tauri-apps/api/core";
import { mount } from "svelte";
import App from "./app/App.svelte";
import { createMockTransport, createTauriTransport } from "./lib/ipc/transport";

const preview = !isTauri();
const transport = preview ? createMockTransport() : createTauriTransport();

function reportFrontendError(kind: string, message: string, stack?: string) {
	void transport.commands.diagReportFrontendErrorV1({ kind, message, stack: stack ?? null }).catch(() => {}); // Reporting failures must not trigger another rejection.
}

window.addEventListener("error", ev => {
	reportFrontendError("window.error", ev.message || "Unknown error", ev.error?.stack);
});

window.addEventListener("unhandledrejection", ev => {
	const reason = ev.reason;
	const msg = reason instanceof Error ? reason.message : String(reason);
	const stack = reason instanceof Error ? reason.stack : undefined;
	reportFrontendError("unhandledrejection", msg, stack);
});

const target = document.getElementById("app");
if (target) {
	mount(App, { target, props: { transport, preview } });
}
document.getElementById("boot-splash")?.remove();
