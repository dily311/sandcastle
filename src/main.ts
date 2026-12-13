import "$/styles/font.css";
import "$shared/ui/base.css";
import { initI18n } from "$/lib/utils/i18n";
import { mount } from "svelte";
import App from "./App.svelte";

async function boot() {
	await initI18n();
	const target = document.getElementById("app")!;
	mount(App, { target });
}

void boot();
