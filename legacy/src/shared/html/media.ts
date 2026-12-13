import { convertFileSrc } from "@tauri-apps/api/core";

/** 본문을 파싱할 때는 주소만 보관한다. 권한을 확인하기 전에 브라우저가 요청을 보내면 안 된다. */
export function mediaPlaceholder(kind: string, src: string, alt = ""): HTMLSpanElement | null {
	if (!["img", "audio", "video"].includes(kind) || !/^https:\/\//i.test(src.trim())) return null;
	let url: URL;
	try {
		url = new URL(src);
	} catch {
		return null;
	}
	if (url.username || url.password) return null;
	const marker = document.createElement("span");
	marker.dataset.scMedia = kind;
	marker.dataset.url = url.href;
	marker.textContent = alt;
	return marker;
}

/** 이미 허용 목록으로 거른 본문에만 사용한다. 앱 창의 img-src, media-src 정책은 그대로 둔다. */
export function renderMedia(html: string, allowed: boolean): string {
	if (!allowed || !html.includes("data-sc-media=")) return html;
	const tpl = document.createElement("template");
	tpl.innerHTML = html;
	for (const marker of tpl.content.querySelectorAll<HTMLElement>("span[data-sc-media][data-url]")) {
		const kind = marker.dataset.scMedia!;
		const src = marker.dataset.url!;
		const alt = marker.textContent ?? "";
		const frame = document.createElement("iframe");
		frame.className = "sc-external-media";
		frame.setAttribute("sandbox", "allow-scripts");
		frame.referrerPolicy = "no-referrer";
		frame.loading = "lazy";
		frame.title = alt || kind;
		frame.style.cssText = "display:block;border:0;width:100%;max-width:100%;height:120px";
		frame.src = convertFileSrc("media", "htmlview") + "#" + new URLSearchParams({ kind, src, alt });
		marker.replaceWith(frame);
	}
	return tpl.innerHTML;
}

export function resizeMedia(event: MessageEvent) {
	const data = event.data;
	if (data?.type !== "sc-media-height" || !Number.isFinite(data.h) || data.h <= 0 || !event.source) return;
	for (const frame of document.querySelectorAll<HTMLIFrameElement>("iframe.sc-external-media")) {
		if (event.source === frame.contentWindow) {
			frame.style.height = Math.min(900, Math.ceil(data.h)) + "px";
			return;
		}
	}
}
