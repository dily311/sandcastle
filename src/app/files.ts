import type { commands as Commands } from "$/lib/bindings";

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
export async function stage(commands: typeof Commands, file: File): Promise<string> {
	let path: string | null = null;
	for (let at = 0; at < file.size || path === null; at += CHUNK) {
		path = await commands.fileStageV1({ fileName: file.name, dataBase64: await base64(file.slice(at, at + CHUNK)), appendTo: path });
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
		SandcastleFiles?: { save(name: string, mimeType: string, dataBase64: string): void };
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
