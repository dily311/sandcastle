import { invoke } from "@tauri-apps/api/core";
import { mount } from "svelte";
import App from "./App.svelte";

function reportFrontendError(kind: string, message: string, stack?: string) {
	void invoke("diag_report_frontend_error_v1", {
		entry: { kind, message, stack: stack ?? null },
	}).catch(() => {
		// Ignore when running outside Tauri webview (e.g., plain browser / vitest).
	});
}

window.addEventListener("error", (ev) => {
	reportFrontendError("window.error", ev.message || "Unknown error", ev.error?.stack);
});

window.addEventListener("unhandledrejection", (ev) => {
	const reason = ev.reason;
	const msg = reason instanceof Error ? reason.message : String(reason);
	const stack = reason instanceof Error ? reason.stack : undefined;
	reportFrontendError("unhandledrejection", msg, stack);
});

const target = document.getElementById("app");
if (target) {
	mount(App, { target });
}

const splash = document.getElementById("boot-splash");
if (splash) {
	splash.remove();
}
