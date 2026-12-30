import type { commands as Commands } from "$/lib/bindings";
import { isTauri } from "@tauri-apps/api/core";
import { isRemoteCommands } from "$/lib/ipc/remoteTransport";

const CHUNK = 3 * 256 * 1024;

export async function base64(blob: Blob): Promise<string> {
	const url = await new Promise<string>((done, fail) => {
		const reader = new FileReader();
		reader.onload = () => done(String(reader.result));
		reader.onerror = () => fail(reader.error ?? new Error("read failed"));
		reader.readAsDataURL(blob);
	});
	return url.slice(url.indexOf(",") + 1);
}
/** Sends a picked file to the backend in pieces and returns its path there. */
export async function stage(commands: typeof Commands, file: File, onsent?: (bytes: number) => void): Promise<string> {
	let path: string | null = null;
	for (let at = 0; at < file.size || path === null; at += CHUNK) {
		path = await commands.fileStageV1({ fileName: file.name, dataBase64: await base64(file.slice(at, at + CHUNK)), appendTo: path });
		onsent?.(Math.min(file.size, at + CHUNK));
	}
	return path;
}
/** Phone photos are far larger than any place they are shown in. */
export async function shrink(file: File, longest = 1024): Promise<Blob> {
	const image = await createImageBitmap(file);
	const scale = Math.min(1, longest / Math.max(image.width, image.height));
	const canvas = document.createElement("canvas");
	canvas.width = Math.round(image.width * scale);
	canvas.height = Math.round(image.height * scale);
	canvas.getContext("2d")!.drawImage(image, 0, 0, canvas.width, canvas.height);
	image.close();
	return new Promise((done, fail) => canvas.toBlob(blob => (blob ? done(blob) : fail(new Error("no picture"))), "image/webp", 0.9));
}
/** Whether a picture moves: a GIF, or a WebP or PNG that says so at its beginning. */
export async function moves(file: File): Promise<boolean> {
	if (file.type === "image/gif") return true;
	if (file.type !== "image/webp" && file.type !== "image/png") return false;
	const start = String.fromCharCode(...new Uint8Array(await file.slice(0, 64).arrayBuffer()));
	return start.includes(file.type === "image/webp" ? "ANIM" : "acTL");
}
export function pick(accept: string, multiple: boolean): Promise<File[]> {
	return new Promise(done => {
		const input = document.createElement("input");
		input.type = "file";
		input.accept = accept;
		input.multiple = multiple;
		input.onchange = () => done([...(input.files ?? [])]);
		input.oncancel = () => done([]);
		input.click();
	});
}

/** Android's WebView cannot download, so the activity asks where to put the file. */
declare global {
	interface Window {
		SandcastleFiles?: { save(name: string, mimeType: string, dataBase64: string): void; saveFrom?(path: string, name: string, mimeType: string): void };
	}
}
export async function saveFile(name: string, blob: Blob): Promise<void> {
	if (window.SandcastleFiles) return window.SandcastleFiles.save(name, blob.type, await base64(blob));
	const link = document.createElement("a");
	link.href = URL.createObjectURL(blob);
	link.download = name;
	link.click();
	setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}
/** Past this a browser without a save picker would hold the whole file in memory at once. */
export const MAX_BROWSER_BLOB_BYTES = 256 * 1024 * 1024;
interface SavePicker {
	showSaveFilePicker(options: { suggestedName: string; types?: { accept: Record<string, string[]> }[] }): Promise<{ createWritable(): Promise<{ write(data: BufferSource): Promise<void>; close(): Promise<void>; abort(): Promise<void> }> }>;
}
const bytesOf = (dataBase64: string) => Uint8Array.from(atob(dataBase64), c => c.charCodeAt(0));
const isAbort = (error: unknown) => error instanceof DOMException && error.name === "AbortError";
async function* piecesOf(commands: typeof Commands, path: string) {
	for (let offset: string | null = "0"; offset !== null; ) {
		const piece: { dataBase64: string; nextOffset: string | null } = await commands.fileReadV1(path, offset);
		yield bytesOf(piece.dataBase64);
		offset = piece.nextOffset;
	}
}
/** Hands over a file the engine wrote to a path from `fileOutV1`. Large backups go straight from disk to disk wherever the platform allows. */
export async function saveWritten(commands: typeof Commands, path: string, name: string, mimeType: string, remote = false, { maxBlobBytes = MAX_BROWSER_BLOB_BYTES } = {}): Promise<void> {
	// Remote mode returns peer-scoped opaque file IDs, never local paths, so they are always read in pieces.
	const local = !remote && !isRemoteCommands(commands);
	if (local && window.SandcastleFiles?.saveFrom) return window.SandcastleFiles.saveFrom(path, name, mimeType);
	if (local && isTauri()) {
		try {
			await commands.fileSaveWrittenV1(path, name);
			return;
		} catch (error) {
			if ((error as { code?: string } | null)?.code !== "FILE_SAVE_UNSUPPORTED") throw error;
		}
	}
	if (!window.SandcastleFiles && "showSaveFilePicker" in window) {
		let file;
		try {
			const handle = await (window as unknown as SavePicker).showSaveFilePicker({ suggestedName: name });
			file = await handle.createWritable();
		} catch (error) {
			if (isAbort(error)) return;
			throw error;
		}
		try {
			for await (const bytes of piecesOf(commands, path)) await file.write(bytes);
			await file.close();
		} catch (error) {
			await file.abort().catch(() => {});
			throw error;
		}
		return;
	}
	const parts: Uint8Array<ArrayBuffer>[] = [];
	let size = 0;
	for await (const bytes of piecesOf(commands, path)) {
		size += bytes.byteLength;
		if (size > maxBlobBytes) throw new Error(`FILE_TOO_LARGE: ${name} is over ${Math.floor(maxBlobBytes / 1024 / 1024)} MiB; save it from the app or a browser that can pick where to save`);
		parts.push(bytes);
	}
	await saveFile(name, new Blob(parts, { type: mimeType }));
}
/** Any picture the page can show, as base64 of a PNG. */
export async function asPng(url: string): Promise<string> {
	const image = new Image();
	image.src = url;
	await image.decode();
	const canvas = document.createElement("canvas");
	canvas.width = image.naturalWidth;
	canvas.height = image.naturalHeight;
	canvas.getContext("2d")!.drawImage(image, 0, 0);
	const blob = await new Promise<Blob>((done, fail) => canvas.toBlob(made => (made ? done(made) : fail(new Error("no picture"))), "image/png"));
	return base64(blob);
}
