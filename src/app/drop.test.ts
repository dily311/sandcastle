import { afterEach, describe, expect, it, vi } from "vitest";
import { accepts, drop, refuse } from "./drop";

const file = (name: string, type = "") => new File(["x"], name, { type });
function hold(kind: "dragover" | "drop" | "dragleave", files: File[], types = ["Files"]) {
	const event = new Event(kind, { bubbles: true, cancelable: true });
	return Object.assign(event, { dataTransfer: { types, files, dropEffect: "none" }, relatedTarget: null }) as unknown as DragEvent;
}
function place(html: string, on: string, ...[accept, take, where]: Parameters<typeof drop>) {
	document.body.innerHTML = html;
	return drop(accept, take, where)(document.querySelector<HTMLElement>(on)!);
}
afterEach(() => void (document.body.innerHTML = ""));

describe("파일 끌어다 놓기", () => {
	it("고르는 창과 같은 파일만 받는다", () => {
		expect(accepts("image/*,.zip", file("a.png", "image/png"))).toBe(true);
		expect(accepts("image/*,.zip", file("A.ZIP"))).toBe(true);
		expect(accepts("image/*,.zip", file("a.json", "application/json"))).toBe(false);
	});
	it("둘레 어디에 놓아도 받고, 맞지 않는 파일은 뺀다", () => {
		const take = vi.fn();
		place("<main><p></p><button></button></main>", "button", "image/*", take, { over: "main" });
		const [main, words] = [document.querySelector("main")!, document.querySelector("p")!];
		words.dispatchEvent(hold("dragover", []));
		expect(main).toHaveAttribute("data-drop-here");
		const picture = file("a.png", "image/png");
		words.dispatchEvent(hold("drop", [picture, file("b.txt", "text/plain")]));
		expect(take).toHaveBeenCalledExactlyOnceWith([picture]);
		expect(main).not.toHaveAttribute("data-drop-here");
	});
	it("안쪽이 먼저 받고, 창 위에 놓은 것은 뒤의 화면이 받지 않는다", () => {
		const [outer, inner] = [vi.fn(), vi.fn()];
		place("<main><p></p><dialog><i></i></dialog></main>", "main", ".json", outer);
		drop(".json", inner)(document.querySelector("p")!);
		document.querySelector("p")!.dispatchEvent(hold("drop", [file("a.json")]));
		expect([inner.mock.calls.length, outer.mock.calls.length]).toEqual([1, 0]);
		document.querySelector("i")!.dispatchEvent(hold("drop", [file("a.json")]));
		expect(outer).not.toHaveBeenCalled();
	});
	it("받는 곳이 아니면 앱 대신 파일이 열리지 않게 막고, 글을 끄는 것은 그대로 둔다", () => {
		const [dropped, words] = [hold("drop", [file("a.png")]), hold("drop", [], ["text/plain"])];
		refuse(dropped);
		refuse(words);
		expect([dropped.defaultPrevented, words.defaultPrevented]).toEqual([true, false]);
	});
});
