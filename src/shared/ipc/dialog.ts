import { open, save } from "@tauri-apps/plugin-dialog";
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { toasts } from "$shared/stores/toast.svelte";

const t = (key: string) => get(_)(key);

export interface Filter {
	name: string;
	extensions: string[];
}

const plainFilters = (filters: Filter[]): Filter[] =>
	filters.map((f) => ({ name: f.name, extensions: [...f.extensions] }));

export async function pickFiles(filters: Filter[], multiple = true): Promise<string[]> {
	try {
		const r = await open({ multiple, filters: plainFilters(filters), directory: false });
		if (!r) return [];
		return Array.isArray(r) ? r : [r];
	} catch (e) {
		toasts.error(t("dialog.cannotPickFile"), String(e));
		return [];
	}
}

export async function pickSavePath(defaultPath: string, filters: Filter[]): Promise<string | null> {
	try {
		return await save({ defaultPath, filters: plainFilters(filters) });
	} catch (e) {
		toasts.error(t("dialog.cannotPickSave"), String(e));
		return null;
	}
}

export const IMAGE_FILES: Filter = {
	get name() {
		return t("dialog.filterImage");
	},
	extensions: ["png", "jpg", "jpeg", "webp", "gif"],
};
export const ST_FILES: Filter = { name: "SillyTavern", extensions: ["png", "json", "jsonl"] };
export const CARD_FILES: Filter = { name: "SillyTavern", extensions: ["png", "json", "charx"] };
export const JSON_FILES: Filter = { name: "JSON", extensions: ["json"] };
export const ZIP_FILES: Filter = { name: "ZIP", extensions: ["zip"] };
