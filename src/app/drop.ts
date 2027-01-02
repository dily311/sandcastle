import type { Attachment } from "svelte/attachments";
import { t } from "$/i18n/index.svelte";
import { showInfo } from "$/ui/notices.svelte";

const HERE = "dropHere";
const hasFiles = (e: DragEvent) => e.dataTransfer?.types.includes("Files") ?? false;
/** Whether a file is one that a field with this `accept` would offer. */
export const accepts = (accept: string, file: File) =>
	accept.split(",").some(one => (one.startsWith(".") ? file.name.toLowerCase().endsWith(one) : one.endsWith("/*") ? file.type.startsWith(one.slice(0, -1)) : file.type === one));

interface Where {
	/** Only the first file is taken. */
	one?: boolean;
	/** The nearest place around it that takes files in its stead, so that they need not be aimed. */
	over?: string;
}
/** Takes dropped files where a button asks for them. `accept` reads like that of a file field. */
export function drop(accept: string, take: (files: File[]) => unknown, { one = false, over }: Where = {}): Attachment<HTMLElement> {
	return element => {
		const place = (over && element.closest<HTMLElement>(over)) || element;
		const window = place.closest("dialog");
		// What is dropped on a dialog is not for the page under it.
		const mine = (e: DragEvent) => hasFiles(e) && (e.target as Element).closest("dialog") === window;
		const leave = () => delete place.dataset[HERE];
		const onover = (e: DragEvent) => {
			if (!mine(e)) return;
			e.preventDefault();
			e.stopPropagation();
			e.dataTransfer!.dropEffect = "copy";
			for (const other of document.querySelectorAll<HTMLElement>("[data-drop-here]")) if (other !== place) delete other.dataset[HERE];
			place.dataset[HERE] = "";
		};
		const onleave = (e: DragEvent) => void (place.contains(e.relatedTarget as Node | null) || leave());
		const ondrop = (e: DragEvent) => {
			if (!mine(e)) return;
			e.preventDefault();
			e.stopPropagation();
			leave();
			const files = [...e.dataTransfer!.files].filter(file => accepts(accept, file)).slice(0, one ? 1 : undefined);
			if (files.length) take(files);
			else showInfo(t("drop.none"));
		};
		place.addEventListener("dragover", onover);
		place.addEventListener("dragleave", onleave);
		place.addEventListener("drop", ondrop);
		return () => {
			leave();
			place.removeEventListener("dragover", onover);
			place.removeEventListener("dragleave", onleave);
			place.removeEventListener("drop", ondrop);
		};
	};
}
/** Anywhere else a dropped file would open in place of the app. */
export function refuse(e: DragEvent) {
	if (!hasFiles(e)) return;
	e.preventDefault();
	if (e.type === "dragover") {
		e.dataTransfer!.dropEffect = "none";
		for (const place of document.querySelectorAll<HTMLElement>("[data-drop-here]")) delete place.dataset[HERE];
	}
}
