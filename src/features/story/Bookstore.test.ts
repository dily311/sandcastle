import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const ipc = vi.hoisted(() => ({
	bookLoad: vi.fn(),
	bookAction: vi.fn(),
	bookCancel: vi.fn(),
	getAllApiProfile: vi.fn(),
}));
vi.mock("$shared/ipc/client", () => ({
	commands: ipc,
	call: (p: Promise<unknown>) => p,
}));
vi.mock("$app/nav.svelte", () => ({ nav: { go: vi.fn() } }));

import Bookstore from "./Bookstore.svelte";

type L = { id: string; channel: string; author: string; text: string; audience: number; hour?: number | null };
const line = (l: L) => ({ day: 1, place: "서점", pinned: false, hour: null, ...l });
const view = (lines: L[] = [], head = "h0") => ({
	branch: "main",
	head,
	branches: [["main", "본편"]],
	interrupted: false,
	lines: [line({ id: "s0", channel: "scene", author: "", text: "서점 문이 열렸다.", audience: 7 }), ...lines.map(line)],
});

const dialog = (label: string) => document.querySelector<HTMLDialogElement>(`dialog[aria-label="${label}"]`)!;
const isOpen = (d: HTMLDialogElement) => d.hasAttribute("open");

async function open() {
	render(Bookstore, { props: { onclose: vi.fn() } });
	await screen.findByText("서점 문이 열렸다.");
	expect(screen.queryByLabelText("서점 메신저")).toBeNull();
	await fireEvent.click(screen.getByRole("button", { name: "폰" }));
	return screen.getByLabelText("서점 메신저");
}

describe("Bookstore", () => {
	beforeAll(() => {
		HTMLDialogElement.prototype.showModal = function () {
			this.setAttribute("open", "");
		};
		HTMLDialogElement.prototype.close = function () {
			this.removeAttribute("open");
		};
	});

	beforeEach(() => {
		localStorage.clear();
		ipc.bookLoad.mockResolvedValue(view());
		ipc.getAllApiProfile.mockResolvedValue([]);
		ipc.bookAction.mockReset();
		ipc.bookCancel.mockResolvedValue(null);
	});

	afterEach(() => {
		cleanup();
		vi.clearAllMocks();
	});

	it("opening and reading make no paid action", async () => {
		await open();
		expect(ipc.bookLoad).toHaveBeenCalledWith("main");
		await fireEvent.click(screen.getByRole("button", { name: "읽기" }));
		expect(screen.queryByLabelText("본문 쓰기")).toBeNull();
		expect(screen.queryByLabelText("문자 쓰기")).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "쓰기" }));
		expect(ipc.bookAction).not.toHaveBeenCalled();
		expect(isOpen(dialog("생성 확인"))).toBe(false);
	});

	it("sample reply keeps party and text, and lands in the same thread", async () => {
		const panel = await open();
		ipc.bookAction.mockResolvedValue(
			view(
				[
					{ id: "m1", channel: "sms", author: "나", text: "오늘 문 열어?", audience: 3 },
					{ id: "m2", channel: "sms", author: "유나", text: "응, 기다릴게.", audience: 3 },
					{ id: "m3", channel: "sms", author: "민지", text: "민지 문자", audience: 5 },
				],
				"h1",
			),
		);
		await fireEvent.input(within(panel).getByLabelText("문자 쓰기"), { target: { value: "오늘 문 열어?" } });
		await fireEvent.click(within(panel).getByRole("button", { name: "문자 보내기" }));

		expect(ipc.bookAction).toHaveBeenCalledTimes(1);
		expect(ipc.bookAction).toHaveBeenCalledWith(
			expect.objectContaining({ op: "reply", party: 3, text: "오늘 문 열어?", profile: null, head: "h0" }),
		);
		const reply = await within(panel).findByText("응, 기다릴게.");
		const messages = panel.querySelector<HTMLElement>(".messages")!;
		const mine = within(messages).getByText("오늘 문 열어?").closest(".bubble")!;
		expect(mine).toHaveClass("mine");
		expect(messages.querySelectorAll(".bubble.mine")).toHaveLength(1);
		expect(reply.closest(".messages")).toBe(messages);
		expect(within(messages).queryByText("민지 문자")).toBeNull();
		expect(within(panel).getByRole("button", { name: "유나" })).toHaveAttribute("aria-pressed", "true");
		expect(within(panel).getByLabelText("문자 쓰기")).toHaveValue("");
	});

	it("meet asks first; cancel does nothing, blank confirm runs exactly one action", async () => {
		const panel = await open();
		const confirm = dialog("생성 확인");
		await fireEvent.click(within(panel).getByRole("button", { name: "대화 전환" }));
		expect(isOpen(confirm)).toBe(true);
		expect(within(confirm).getByText("유나 만나기")).toBeInTheDocument();
		await fireEvent.click(within(confirm).getByText("취소"));
		expect(isOpen(confirm)).toBe(false);
		expect(ipc.bookAction).not.toHaveBeenCalled();

		let resolve!: (v: unknown) => void;
		ipc.bookAction.mockReturnValue(new Promise((r) => (resolve = r)));
		await fireEvent.click(within(panel).getByRole("button", { name: "대화 전환" }));
		expect(within(confirm).getByLabelText("상황 한 줄")).toHaveValue("");
		const go = within(confirm).getByText("이어가기");
		await fireEvent.click(go);
		await fireEvent.click(go);
		expect(ipc.bookAction).toHaveBeenCalledTimes(1);
		expect(ipc.bookAction).toHaveBeenCalledWith(expect.objectContaining({ op: "meet", party: 3, text: "" }));
		resolve(view([], "h1"));
		await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
		expect(ipc.bookAction).toHaveBeenCalledTimes(1);
	});

	it("keeps a cancelled meeting note and unsent scene with their original audience", async () => {
		const panel = await open();
		const confirm = dialog("생성 확인");
		await fireEvent.input(screen.getByLabelText("본문 쓰기"), { target: { value: "세 사람에게" } });
		const meet = within(panel).getByRole("button", { name: "대화 전환" });
		await fireEvent.click(meet);
		await fireEvent.input(within(confirm).getByLabelText("상황 한 줄"), { target: { value: "선물" } });
		await fireEvent.click(within(confirm).getByText("취소"));
		await fireEvent.click(within(panel).getByRole("button", { name: "민지" }));
		await fireEvent.click(meet);
		expect(within(confirm).getByLabelText("상황 한 줄")).toHaveValue("");
		const next = view([{ id: "m1", channel: "scene", author: "서술", text: "민지가 왔다.", audience: 5 }], "h1");
		ipc.bookAction.mockResolvedValue(next);
		await fireEvent.click(within(confirm).getByText("이어가기"));
		await screen.findByText("민지가 왔다.");
		expect(screen.getByLabelText("본문 쓰기")).toHaveValue("");
		await fireEvent.click(screen.getByRole("button", { name: "장면 이어 받기" }));
		expect(ipc.bookAction).toHaveBeenLastCalledWith(expect.objectContaining({ op: "write", party: 5, text: "" }));
	});

	it("paid profile must confirm, and a failed action keeps the draft", async () => {
		ipc.getAllApiProfile.mockResolvedValue([
			{ id: "p1", name: "유료", model: "big-model", formatType: "openai" },
			{ id: "v1", name: "음성", model: "voice", formatType: "elevenlabs" },
		]);
		const panel = await open();
		await fireEvent.click(screen.getByRole("button", { name: "서점 설정" }));
		const select = within(dialog("서점 설정")).getByLabelText("응답 방식") as HTMLSelectElement;
		await waitFor(() => expect(select.querySelectorAll("option")).toHaveLength(2));
		await fireEvent.change(select, { target: { value: "p1" } });
		await fireEvent.click(within(dialog("서점 설정")).getByText("완료"));

		ipc.bookAction.mockRejectedValue(new Error("network down"));
		const box = within(panel).getByLabelText("문자 쓰기");
		await fireEvent.input(box, { target: { value: "비싼 문자" } });
		await fireEvent.click(within(panel).getByRole("button", { name: "문자 보내기" }));

		const confirm = dialog("생성 확인");
		expect(isOpen(confirm)).toBe(true);
		expect(confirm.textContent).toContain("big-model · API 생성 1회");
		expect(ipc.bookAction).not.toHaveBeenCalled();

		await fireEvent.click(within(confirm).getByText("이어가기"));
		expect(ipc.bookAction).toHaveBeenCalledTimes(1);
		expect(ipc.bookAction).toHaveBeenCalledWith(expect.objectContaining({ op: "reply", profile: "p1", text: "비싼 문자" }));
		expect(await screen.findByRole("alert")).toHaveTextContent("network down");
		expect(within(panel).getByLabelText("문자 쓰기")).toHaveValue("비싼 문자");
	});

	it("phone starts closed; the story has no SMS shortcuts, and 한 달 뒤로 lives in the plus menu", async () => {
		render(Bookstore, { props: { onclose: vi.fn() } });
		await screen.findByText("서점 문이 열렸다.");
		expect(screen.queryByLabelText("서점 메신저")).toBeNull();
		expect(screen.getByRole("button", { name: "폰" })).toHaveAttribute("aria-pressed", "false");
		expect(screen.queryByText("문자 보기")).toBeNull();
		expect(screen.queryByRole("button", { name: "한 달 뒤로" })).toBeNull();

		ipc.bookAction.mockResolvedValue(view([], "h1"));
		await fireEvent.click(screen.getByRole("button", { name: "장면 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "한 달 뒤로" }));
		expect(ipc.bookAction).toHaveBeenCalledTimes(1);
		expect(ipc.bookAction).toHaveBeenCalledWith(expect.objectContaining({ op: "later" }));
		await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
		expect(screen.queryByLabelText("서점 메신저")).toBeNull();
	});

	it("switching mode or branch closes the phone; read mode stays read-only", async () => {
		const sms = [{ id: "m1", channel: "sms", author: "나", text: "내 문자", audience: 3 }];
		ipc.bookLoad.mockResolvedValue({ ...view(sms), branches: [["main", "본편"], ["b2", "갈래"]] });
		await open();
		await fireEvent.click(screen.getByRole("button", { name: "읽기" }));
		expect(screen.queryByLabelText("서점 메신저")).toBeNull();

		const pill = screen.getByRole("button", { name: "연락 1건" });
		expect(screen.queryByText("내 문자")).toBeNull();
		await fireEvent.click(pill);
		await fireEvent.click(screen.getByRole("button", { name: "폰에서 보기" }));
		const panel = screen.getByLabelText("서점 메신저");
		expect(within(panel).getByText("내 문자")).toBeInTheDocument();
		expect(within(panel).queryByLabelText("문자 쓰기")).toBeNull();
		expect(within(panel).queryByRole("button", { name: "문자 메뉴" })).toBeNull();
		expect(within(panel).queryByRole("button", { name: "대화 전환" })).toBeNull();
		expect(screen.queryByLabelText("본문 쓰기")).toBeNull();
		await fireEvent.contextMenu(within(panel).getByText("내 문자"));
		expect(screen.queryByRole("menu")).toBeNull();

		await fireEvent.click(screen.getByRole("button", { name: "쓰기" }));
		expect(screen.queryByLabelText("서점 메신저")).toBeNull();
		expect(screen.queryByText("내 문자")).toBeNull();
		expect(screen.queryByRole("button", { name: /연락/ })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "읽기" }));
		expect(screen.getByRole("button", { name: "연락 1건" })).toHaveAttribute("aria-expanded", "false");
		await fireEvent.click(screen.getByRole("button", { name: "쓰기" }));
		await fireEvent.click(screen.getByRole("button", { name: "폰" }));
		ipc.bookLoad.mockResolvedValue({ ...view(), branch: "b2", branches: [["main", "본편"], ["b2", "갈래"]] });
		await fireEvent.change(screen.getByLabelText("이야기 갈래"), { target: { value: "b2" } });
		await waitFor(() => expect(ipc.bookLoad).toHaveBeenLastCalledWith("b2"));
		await waitFor(() => expect(screen.queryByLabelText("서점 메신저")).toBeNull());
		expect(ipc.bookAction).not.toHaveBeenCalled();
	});

	it("pin lives only in a discreet overflow menu and shows no memory status", async () => {
		ipc.bookLoad.mockResolvedValue(
			view([
				{ id: "m1", channel: "sms", author: "나", text: "두 번 두드려 줘", audience: 3 },
				{ id: "m2", channel: "sms", author: "유나", text: "알았어.", audience: 3 },
			]),
		);
		const panel = await open();
		expect(within(panel).queryByText(/기억/)).toBeNull();
		expect(within(panel).getAllByRole("button", { name: "문자 메뉴" })).toHaveLength(1);

		const pinned = view([{ id: "m1", channel: "sms", author: "나", text: "두 번 두드려 줘", audience: 3 }], "h1");
		pinned.lines[1].pinned = true;
		ipc.bookAction.mockResolvedValue(pinned);
		await fireEvent.click(within(panel).getByRole("button", { name: "문자 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "유나가 기억하게" }));
		expect(ipc.bookAction).toHaveBeenCalledTimes(1);
		expect(ipc.bookAction).toHaveBeenCalledWith(expect.objectContaining({ op: "pin", text: "m1", party: 3 }));
		await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
		expect(within(panel).queryByText(/기억/)).toBeNull();
		const sent = within(panel).getByText("두 번 두드려 줘", { selector: ".sc-bubble" });
		expect(sent.closest(".sc-bubble-group")).toHaveAttribute("id", "phone-m1");

		await fireEvent.contextMenu(sent);
		expect(await screen.findByRole("menuitem", { name: "기억에서 빼기" })).toBeInTheDocument();
	});
});
