// 가로로 넘치는 줄(탭 줄 등)에 "옆에 더 있음"을 보여 준다 (M96-1).
// 노드에 data-more="left" | "right" | "both"를 붙여 가려진 쪽 끝을 흐리게 하고(base.css [data-more]),
// 노드 앞뒤에 작은 화살표 단추를 두어 누르면 그쪽으로 넘긴다. 키보드·화면 읽기는 탭 자체로 다니므로 단추는 숨김.

export function moreSides(scrollLeft: number, scrollWidth: number, clientWidth: number): "left" | "right" | "both" | null {
	const left = scrollLeft > 1;
	const right = scrollLeft + clientWidth < scrollWidth - 1;
	return left && right ? "both" : left ? "left" : right ? "right" : null;
}

const CHEVRON = (d: string) =>
	`<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${d}"/></svg>`;

function edgeButton(dir: -1 | 1, node: HTMLElement) {
	const b = document.createElement("button");
	b.type = "button";
	b.className = `sc-more-edge ${dir < 0 ? "left" : "right"}`;
	b.tabIndex = -1;
	b.setAttribute("aria-hidden", "true");
	b.innerHTML = CHEVRON(dir < 0 ? "m15 18-6-6 6-6" : "m9 18 6-6-6-6");
	b.hidden = true;
	b.addEventListener("click", () => node.scrollBy({ left: dir * Math.max(80, node.clientWidth * 0.7), behavior: "smooth" }));
	return b;
}

export function overflowFade(node: HTMLElement) {
	const prev = edgeButton(-1, node);
	const next = edgeButton(1, node);
	node.before(prev);
	node.after(next);
	const update = () => {
		const side = moreSides(node.scrollLeft, node.scrollWidth, node.clientWidth);
		if (side) node.dataset.more = side;
		else delete node.dataset.more;
		prev.hidden = side !== "left" && side !== "both";
		next.hidden = side !== "right" && side !== "both";
	};
	const ro = new ResizeObserver(update);
	ro.observe(node);
	const mo = new MutationObserver(update);
	mo.observe(node, { childList: true });
	node.addEventListener("scroll", update, { passive: true });
	update();
	return {
		destroy() {
			ro.disconnect();
			mo.disconnect();
			node.removeEventListener("scroll", update);
			prev.remove();
			next.remove();
		},
	};
}
