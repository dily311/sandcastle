/// <reference types="node" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const cargo = readFileSync("src-tauri/Cargo.toml", "utf8");
const config = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
const section = (name: string) => {
	const header = "[" + name + "]";
	const start = cargo.indexOf(header);
	expect(start).toBeGreaterThanOrEqual(0);
	return cargo.slice(start + header.length).split(/^\[/m)[0];
};

describe("local main-window developer tools", () => {
	it("enables the release feature only for Windows, not shared or Android dependencies", () => {
		const windows = section("target.'cfg(target_os = \"windows\")'.dependencies");
		expect(windows).toMatch(/^tauri\s*=\s*\{[^\n]*features\s*=\s*\[[^\]]*"devtools"/m);
		expect(section("dependencies")).not.toContain('"devtools"');
		expect(section("target.'cfg(target_os = \"android\")'.dependencies")).not.toContain('"devtools"');
	});
	it("allows the built-in inspector for the main app and preserves browser accelerator keys", () => {
		expect(config.app.windows.filter((window: { devtools?: boolean }) => window.devtools).map((window: { label: string }) => window.label)).toEqual(["main"]);
		const main = config.app.windows.find((window: { label: string }) => window.label === "main");
		expect(main.browserAcceleratorKeys).not.toBe(false);
	});
	it("denies the internal devtools IPC in the only main-window capability", () => {
		const capability = JSON.parse(readFileSync("src-tauri/capabilities/default.json", "utf8"));
		expect(capability.windows).toEqual(["main"]);
		expect(capability.permissions).toContain("core:webview:deny-internal-toggle-devtools");
	});
	it("keeps both isolated widget webviews explicitly disabled", () => {
		for (const file of ["src-tauri/src/shimeji.rs", "src-tauri/src/ipc/music_widget_commands.rs"]) {
			const source = readFileSync(file, "utf8");
			const webview = source.slice(source.indexOf("tauri::WebviewWindowBuilder::new")).split(".build()")[0];
			expect(webview).toContain(".devtools(false)");
		}
	});
});
