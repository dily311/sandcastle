import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, within } from "@testing-library/svelte";
import { tick, type ComponentProps } from "svelte";
import StoryReader from "./StoryReader.svelte";
import type { Line } from "./types";
import { getReadPos, setReadPos } from "../character/readPos";

type Props = ComponentProps<typeof StoryReader>;

const line = (o: Partial<Line> & Pick<Line, "id" | "channel">): Line => ({
	author: o.channel === "scene" ? "" : "서연",
	text: `${o.id} 본문`,
	day: 1,
	pinned: false,
	place: "도서관",
	...o,
});
const scene = (id: string, o: Partial<Line> = {}) => line({ id, channel: "scene", ...o });
const sms = (id: string, o: Partial<Line> = {}) => line({ id, channel: "sms", ...o });

const props = (o: Partial<Props> = {}): Props => ({ lines: [], branchId: "b1", reading: false, onphone: vi.fn(), onfork: vi.fn(), ...o });

let undoGeometry: (() => void) | null = null;

/** 브라우저 스크롤 흉내: 보이는 msg- 칸마다 itemHeight, 스크롤 칸 높이는 clientHeight. 마운트 전에 깔아 복원까지 잰다 */
function installGeometry(clientHeight = 400, itemHeight = 300) {
	const tops = new WeakMap<Element, number>();
	const anchors = (el: Element) => Array.from(el.querySelectorAll('[id^="msg-"]'));
	const keys = ["scrollTop", "scrollHeight", "clientHeight"] as const;
	const originals = keys.map((k) => [k, Object.getOwnPropertyDescriptor(Element.prototype, k)] as const);
	Object.defineProperty(Element.prototype, "scrollTop", {
		configurable: true,
		get() { return tops.get(this) ?? 0; },
		set(v: number) { tops.set(this, v); },
	});
	Object.defineProperty(Element.prototype, "scrollHeight", { configurable: true, get() { return anchors(this).length * itemHeight; } });
	Object.defineProperty(Element.prototype, "clientHeight", { configurable: true, get: () => clientHeight });
	const rect = (top: number, height: number) => ({ top, bottom: top + height, left: 0, right: 600, width: 600, height, x: 0, y: top, toJSON: () => ({}) }) as DOMRect;
	vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
		const scroller = this.closest(".story-reader");
		if (!scroller) return rect(0, 0);
		if (this === scroller) return rect(0, clientHeight);
		const i = anchors(scroller).indexOf(this);
		return i < 0 ? rect(0, 0) : rect(i * itemHeight - scroller.scrollTop, itemHeight);
	});
	undoGeometry = () => {
		for (const [k, d] of originals) {
			if (d) Object.defineProperty(Element.prototype, k, d);
			else delete (Element.prototype as unknown as Record<string, unknown>)[k];
		}
	};
}

const reader = (c: HTMLElement) => c.querySelector<HTMLElement>(".story-reader")!;
const scrollTo = async (el: HTMLElement, top: number) => {
	el.scrollTop = top;
	await fireEvent.scroll(el);
};

describe("StoryReader", () => {
	beforeAll(() => {
		if (typeof globalThis.CSS?.escape !== "function") {
			Object.defineProperty(globalThis, "CSS", { configurable: true, value: { ...(globalThis.CSS ?? {}), escape: (v: string) => v.replace(/([^\w-])/g, "\\$1") } });
		}
	});
	beforeEach(() => localStorage.clear());
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
		undoGeometry?.();
		undoGeometry = null;
	});

	const mixed = (): Line[] => [
		scene("s1", { text: "창밖으로 비가 내렸다.\n\n책장이 조용히 넘어갔다." }),
		sms("m1", { text: "지금 어디야?", place: "폰" }),
		line({ id: "c1", channel: "call", text: "짧은 통화였다.", place: "폰" }),
		line({ id: "g1", channel: "group", author: "민수", text: "다들 도착했어?", day: 2 }),
		scene("s2", { text: "우리는 한참 말이 없었다." }),
		scene("s3", { day: 2, place: "카페", text: "다음 날 아침, 커피 향이 번졌다." }),
		sms("m2", { author: "나", text: "방금 도착했어.", day: 2, place: "카페" }),
	];

	it("writing renders only scenes with day/place breaks from scenes alone, and no contact traces", () => {
		const { container, getByText, queryByText } = render(StoryReader, { props: props({ lines: mixed() }) });

		expect(getByText("창밖으로 비가 내렸다.")).toBeInTheDocument();
		expect(getByText("책장이 조용히 넘어갔다.")).toBeInTheDocument();
		expect(["s1", "s2", "s3"].every((id) => container.querySelector(`#msg-${id}`))).toBe(true);
		expect(Array.from(container.querySelectorAll(".break"), (b) => b.textContent)).toEqual(["1일째 · 도서관", "2일째 · 카페"]);

		for (const t of ["지금 어디야?", "짧은 통화였다.", "다들 도착했어?", "방금 도착했어.", "폰"]) expect(queryByText(t, { exact: false })).toBeNull();
		expect(container.querySelector("aside, .contact, [aria-expanded]")).toBeNull();
		expect(container.querySelector("#msg-m1, #msg-c1, #msg-g1, #msg-m2")).toBeNull();
		expect(container.textContent).not.toMatch(/연락|폰에서/);
		expect(container.querySelector("header, textarea, input")).toBeNull();
	});

	it("reading shows each contact run as one collapsed pill without preview; expanding opens exact ids on phone", async () => {
		const onphone = vi.fn();
		const { container, getByRole, queryByText } = render(StoryReader, { props: props({ lines: mixed(), reading: true, onphone }) });

		const runs = container.querySelectorAll<HTMLElement>("aside.contact");
		expect(Array.from(runs, (r) => r.dataset.count)).toEqual(["3", "1"]);
		expect(runs[0].id).toBe("msg-m1");
		expect(runs[1].id).toBe("msg-m2");
		expect(queryByText("지금 어디야?", { exact: false })).toBeNull();
		expect(queryByText("서연", { exact: false })).toBeNull();
		expect(container.querySelector("#msg-c1")).toBeNull();
		expect(container.querySelectorAll('[aria-label="폰에서 보기"]')).toHaveLength(0);

		const pill = getByRole("button", { name: "연락 3건" });
		expect(pill).toHaveAttribute("aria-expanded", "false");
		await fireEvent.click(pill);
		expect(pill).toHaveAttribute("aria-expanded", "true");
		expect(runs[0].id).toBe("");
		for (const [id, text] of [["m1", "지금 어디야?"], ["c1", "짧은 통화였다."], ["g1", "다들 도착했어?"]]) {
			const row = container.querySelector<HTMLElement>(`#msg-${id}`)!;
			expect(row).toHaveTextContent(text);
			await fireEvent.click(within(row).getByRole("button", { name: "폰에서 보기" }));
			expect(onphone).toHaveBeenLastCalledWith(id);
		}
		expect(container.querySelector("#msg-c1")).toHaveTextContent("서연 · 통화");
		expect(container.querySelector("#msg-g1")).toHaveTextContent("민수 · 단톡");

		await fireEvent.click(pill);
		expect(pill).toHaveAttribute("aria-expanded", "false");
		expect(runs[0].id).toBe("msg-m1");
		expect(container.querySelector("#msg-c1")).toBeNull();
		expect(onphone).toHaveBeenCalledTimes(3);
	});

	it("never exposes pinned state as markers, highlights, or pin controls in either mode", async () => {
		const lines = [scene("s1", { pinned: true, text: "기억해 둔 장면" }), sms("p1", { author: "나", pinned: true, text: "꼭 다시 만나자." }), sms("p2", { author: "나", text: "조금 늦을 것 같아." })];
		const expectNoMarks = (c: HTMLElement) => {
			expect(c.innerHTML).not.toMatch(/pinned|pin-|highlight|bookmark/i);
			expect(c.textContent).not.toMatch(/기억됨|기억하기/);
			expect(c.querySelector("[aria-pressed], mark")).toBeNull();
		};

		const writing = render(StoryReader, { props: props({ lines }) });
		expect(writing.getByText("기억해 둔 장면")).toBeInTheDocument();
		expect(writing.queryByText("꼭 다시 만나자.")).toBeNull();
		expectNoMarks(writing.container);
		cleanup();

		const { container, getByRole, queryByText } = render(StoryReader, { props: props({ lines, reading: true }) });
		expect(queryByText("꼭 다시 만나자.")).toBeNull();
		expectNoMarks(container);
		await fireEvent.click(getByRole("button", { name: "연락 2건" }));
		expect(container.querySelector("#msg-p1")).toHaveTextContent("꼭 다시 만나자.");
		expect(container.querySelector("#msg-p1")!.className).toBe(container.querySelector("#msg-p2")!.className);
		expectNoMarks(container);
	});

	it("offers an accessible fork on every scene in both modes and never on contacts", async () => {
		const onfork = vi.fn();
		const base = props({ lines: mixed(), onfork });
		const { container, getAllByRole, rerender } = render(StoryReader, { props: base });
		const forks = () => getAllByRole("button", { name: "여기서 분기" });

		expect(forks()).toHaveLength(3);
		await fireEvent.click(forks()[1]);
		expect(onfork).toHaveBeenLastCalledWith("s2");

		await rerender({ ...base, reading: true });
		expect(forks()).toHaveLength(3);
		expect(forks().every((b) => b.closest(".scene"))).toBe(true);
		await fireEvent.click(getAllByRole("button", { name: /연락/ })[0]);
		expect(container.querySelector(".contact .fork")).toBeNull();
		await fireEvent.click(forks()[2]);
		expect(onfork).toHaveBeenLastCalledWith("s3");
	});

	it("keeps the reading anchor across mode switches, mapping a contact anchor to its nearest scene", async () => {
		installGeometry();
		const lines = [scene("s1"), sms("m1"), sms("m2"), scene("s2"), scene("s3")];
		const base = props({ lines, branchId: "t" });
		const { container, getByRole, rerender } = render(StoryReader, { props: base });
		const el = reader(container);

		await scrollTo(el, 450); // writing: s1 s2 s3 → halfway through s2
		await rerender({ ...base, reading: true }); // reading: s1 pill s2 s3
		expect(el.scrollTop).toBe(750);
		expect(getReadPos("t")).toEqual({ messageId: "s2", ratio: 0.5 });
		await rerender({ ...base, reading: false });
		expect(el.scrollTop).toBe(450);

		await rerender({ ...base, reading: true });
		await scrollTo(el, 300); // pill at top
		await rerender({ ...base, reading: false });
		expect(getReadPos("t")).toEqual({ messageId: "m1", ratio: 0 });
		expect(el.scrollTop).toBe(300); // end of s1 = start of s2
		await rerender({ ...base, reading: true });
		expect(getByRole("button", { name: "연락 2건" })).toHaveAttribute("aria-expanded", "false");
	});

	it("remembers and restores the position per branch", async () => {
		installGeometry();
		const a = ["a1", "a2", "a3", "a4"].map((id) => scene(id));
		const b = ["b1", "b2", "b3", "b4"].map((id) => scene(id));
		const base = props({ branchId: "branch-a", lines: a });
		const { container, rerender } = render(StoryReader, { props: base });
		const el = reader(container);

		await scrollTo(el, 450);
		await rerender({ ...base, branchId: "branch-b", lines: b });
		expect(getReadPos("branch-a")).toEqual({ messageId: "a2", ratio: 0.5 });

		await scrollTo(el, 600);
		await rerender({ ...base, branchId: "branch-a", lines: a });
		expect(getReadPos("branch-b")).toEqual({ messageId: "b3", ratio: 0 });
		expect(el.scrollTop).toBe(450);
	});

	it("restores a saved contact id to its pill without auto-opening it", async () => {
		installGeometry();
		const lines = [scene("s1"), sms("m1"), sms("m2"), scene("s2")];

		setReadPos("first", { messageId: "m1", ratio: 0.5 });
		const one = render(StoryReader, { props: props({ branchId: "first", lines, reading: true }) });
		await tick();
		expect(reader(one.container).scrollTop).toBe(450);
		expect(one.getByRole("button", { name: "연락 2건" })).toHaveAttribute("aria-expanded", "false");
		cleanup();

		setReadPos("inner", { messageId: "m2", ratio: 0.5 });
		const { container, getByRole } = render(StoryReader, { props: props({ branchId: "inner", lines, reading: true }) });
		await tick();
		expect(reader(container).scrollTop).toBe(300);
		expect(getByRole("button", { name: "연락 2건" })).toHaveAttribute("aria-expanded", "false");
		expect(container.querySelector("#msg-m2")).toBeNull();
	});

	it("follows appends only when writing at the bottom, and never moves a reader", async () => {
		installGeometry();
		const four = ["l1", "l2", "l3", "l4"].map((id) => scene(id));
		const base = props({ branchId: "live", lines: four });
		const { container, rerender } = render(StoryReader, { props: base });
		const el = reader(container);

		await scrollTo(el, 150);
		const five = [...four, scene("l5")];
		await rerender({ ...base, lines: five });
		expect(el.scrollTop).toBe(150);

		await scrollTo(el, 1100);
		const six = [...five, scene("l6")];
		await rerender({ ...base, lines: six });
		expect(el.scrollTop).toBe(1800);

		await rerender({ ...base, lines: six, reading: true });
		await scrollTo(el, 1400);
		await rerender({ ...base, lines: [...six, sms("m9"), scene("l7")], reading: true });
		expect(el.scrollTop).toBe(1400);
	});
});
