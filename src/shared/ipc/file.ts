import { convertFileSrc } from "@tauri-apps/api/core";

export function fileSrc(path: string | null | undefined): string | null {
	if (!path) return null;
	if (/^(https?:|data:|blob:|asset:)/i.test(path)) return path;
	return convertFileSrc(path);
}

export function imageSrc(
	img: { path: string; thumbnailPath?: string | null; updatedAt: number | null },
	thumb = false,
): string | null {
	const src = fileSrc(thumb ? (img.thumbnailPath ?? img.path) : img.path);
	if (!src) return null;
	return img.updatedAt ? `${src}${src.includes("?") ? "&" : "?"}v=${img.updatedAt}` : src;
}
