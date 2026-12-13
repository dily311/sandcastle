import { convertFileSrc } from "@tauri-apps/api/core";

export function fileSrc(path: string | null | undefined): string | null {
	if (!path) return null;
	if (/^(https?:|data:|blob:|asset:)/i.test(path)) return path;
	return convertFileSrc(path);
}
