// 로컬 파일 경로 → 화면에 쓸 수 있는 URL
import { convertFileSrc } from "@tauri-apps/api/core";
import { appDataDir, join } from "@tauri-apps/api/path";

let generatedDir: string | null = null;
let generatedDirPromise: Promise<string | null> | null = null;

/** `<illust>파일명</illust>` 상대 경로를 해석할 generated 폴더 경로를 한 번 캐시한다 */
export function initGeneratedDir(): Promise<string | null> {
	if (generatedDir !== null) return Promise.resolve(generatedDir);
	if (generatedDirPromise) return generatedDirPromise;
	if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return Promise.resolve(null);
	generatedDirPromise = appDataDir()
		.then((dir) => join(dir, "generated"))
		.then((dir) => {
			generatedDir = dir;
			return dir;
		})
		.catch(() => null);
	return generatedDirPromise;
}

/** 캐릭터 에셋 그림 주소. 같은 키로 다시 올리면 파일 경로가 그대로라 브라우저가 옛 그림을 보여주므로 바뀐 때(updatedAt)를 붙인다 */
export function imageSrc(img: { path: string; thumbnailPath?: string | null; updatedAt: number }, thumb = false): string | null {
	const src = fileSrc(thumb ? (img.thumbnailPath ?? img.path) : img.path);
	return src && `${src}${src.includes("?") ? "&" : "?"}v=${img.updatedAt}`;
}

export function fileSrc(path: string | null | undefined): string | null {
	if (!path) return null;
	if (/^(https?:|data:|blob:|asset:)/i.test(path)) return path;
	return convertFileSrc(path);
}

/** 사용자 삽화(`<illust>`) 경로 → 화면 URL. 파일명만 저장된 경우 앱 generated 폴더로 이어 붙인다 */
export function illustSrc(path: string | null | undefined): string | null {
	if (!path) return null;
	if (/^(https?:|data:|blob:|asset:)/i.test(path)) return path;
	// 이미 절대 경로(예전 메시지)면 그대로 사용
	if (path.includes("/") || path.includes("\\") || /^[a-zA-Z]:/.test(path)) return fileSrc(path);
	if (!generatedDir) return fileSrc(path);
	const sep = generatedDir.includes("\\") ? "\\" : "/";
	const base = generatedDir.endsWith(sep) ? generatedDir : `${generatedDir}${sep}`;
	return fileSrc(`${base}${path}`);
}
