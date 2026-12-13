import "$/styles/font.css";
import "$shared/ui/base.css";
import { initI18n } from "$/lib/utils/i18n";
import { mount, tick } from "svelte";
import App from "./App.svelte";
import { captureGlobalErrors } from "$shared/stores/log.svelte";

async function boot() {
	captureGlobalErrors();
	await initI18n();
	const target = document.getElementById("app")!;
	mount(App, { target });
	await tick();
	document.getElementById("boot")?.remove();
}

void boot();
