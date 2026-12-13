import "$/styles/font.css";
import "$shared/ui/base.css";
import { initI18n } from "$/lib/utils/i18n";
import { mount, tick } from "svelte";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App.svelte";

async function boot() {
	await initI18n();
	const target = document.getElementById("app")!;
	mount(App, { target });
	await tick();
	document.getElementById("boot")?.remove();
	if (isTauri()) await getCurrentWindow().show();
}

void boot();
