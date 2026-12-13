import type { MenuItem } from "$shared/ui/ContextMenu.svelte";

export interface ViewedImage {
	src: string;
	name?: string;
	rename?: () => void | Promise<void>;
	remove?: () => void | Promise<void>;
	info?: { label: string; value: string }[];
	extraItems?: MenuItem[] | (() => MenuItem[]);
}

const actionsOf = new WeakMap<Element, Pick<ViewedImage, "name" | "rename" | "remove" | "info">>();
export function viewerActions(node: Element, actions: Pick<ViewedImage, "name" | "rename" | "remove" | "info">) {
	actionsOf.set(node, actions);
	return {
		update: (a: typeof actions) => void actionsOf.set(node, a),
		destroy: () => void actionsOf.delete(node),
	};
}
export const viewerActionsOf = (node: Element) => actionsOf.get(node);

export function describeSrc(src: string): { name: string; path: string | null } {
	if (/^(data|blob):/i.test(src)) return { name: "", path: null };
	let pathname = src;
	try {
		pathname = new URL(src, window.location.href).pathname;
	} catch {
		// relative path
	}
	let decoded = pathname;
	try {
		decoded = decodeURIComponent(pathname);
	} catch {
		// keep raw
	}
	const last = decoded.split(/[\\/]/).filter(Boolean).pop() ?? "";
	const local = /^(asset:|https?:\/\/asset\.localhost)/i.test(src);
	const name = local || /\.(png|jpe?g|webp|gif|avif|bmp|svg)$/i.test(last) ? last : "";
	const path = local ? decoded.replace(/^\/(?=[a-z]:)/i, "") : null;
	return { name, path };
}

class ImageViewerStore {
	current = $state<ViewedImage | null>(null);

	open(img: ViewedImage) {
		this.current = img;
	}
	patch(p: Partial<ViewedImage>) {
		if (this.current) this.current = { ...this.current, ...p };
	}
	close() {
		this.current = null;
	}
}

export const imageViewer = new ImageViewerStore();
