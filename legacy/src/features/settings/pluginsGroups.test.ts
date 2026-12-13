// 코어 플러그인 목록(Rust CATALOG) · 프론트 PluginId/DEFAULT_OFF · 설정 화면 GROUPS 동기화 검증.
// 새 코어 플러그인을 추가할 때 PluginsSection.svelte GROUPS나 DEFAULT_OFF를 빠뜨리는 실수를 자동으로 잡는다.
import { describe, expect, it } from "vitest";
import pluginsRs from "../../../src-tauri/src/sys/plugins.rs?raw";
import pluginsStore from "../../shared/stores/plugins.svelte.ts?raw";
import pluginsSection from "./PluginsSection.svelte?raw";

function parseRustCatalog(src: string): { id: string; defaultEnabled: boolean }[] {
	const constMap = new Map<string, string>();
	for (const m of src.matchAll(/pub const (\w+):\s*&str\s*=\s*"([^"]+)"/g)) {
		constMap.set(m[1], m[2]);
	}
	const out: { id: string; defaultEnabled: boolean }[] = [];
	const defRe = /Def\s*\{[\s\S]*?id:\s*id::(\w+),[\s\S]*?default_enabled:\s*(true|false)/g;
	for (const m of src.matchAll(defRe)) {
		const id = constMap.get(m[1]);
		if (id) out.push({ id, defaultEnabled: m[2] === "true" });
	}
	return out;
}

function parseStrings(block: string): string[] {
	return [...block.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

describe("core plugin registry sync", () => {
	const catalog = parseRustCatalog(pluginsRs);
	const pluginIdLine = pluginsStore.match(/export type PluginId\s*=\s*([^;]+);/)?.[1] ?? "";
	const defaultOffLine = pluginsStore.match(/const DEFAULT_OFF[^=]*=\s*\[([^\]]+)\]/)?.[1] ?? "";
	const groupsBlock = pluginsSection.match(/const GROUPS[\s\S]*?\]\);/)?.[0] ?? "";
	const separateBlock = pluginsSection.match(/const SEPARATE_UI_IDS[\s\S]*?;/)?.[0] ?? "";

	const tsIds = new Set(parseStrings(pluginIdLine));
	const tsDefaultOff = new Set(parseStrings(defaultOffLine));
	const placedIds = new Set(parseStrings(groupsBlock));
	const separateIds = new Set(parseStrings(separateBlock));

	it("parses Rust CATALOG non-empty", () => {
		expect(catalog.length).toBeGreaterThan(0);
	});

	it("keeps PluginId in sync with Rust CATALOG", () => {
		const rustIds = new Set(catalog.map((c) => c.id));
		expect([...tsIds].sort()).toEqual([...rustIds].sort());
	});

	it("keeps DEFAULT_OFF in sync with Rust default_enabled: false", () => {
		const rustOff = catalog.filter((c) => !c.defaultEnabled).map((c) => c.id).sort();
		expect([...tsDefaultOff].sort()).toEqual(rustOff);
	});

	it("places every core plugin in PluginsSection GROUPS or SEPARATE_UI_IDS", () => {
		const missing = catalog.map((c) => c.id).filter((id) => !placedIds.has(id) && !separateIds.has(id));
		expect(missing).toEqual([]);
	});
});
