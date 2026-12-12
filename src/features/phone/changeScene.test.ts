import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Conversation } from "$features/character/library.svelte";
import { confirmStore, promptText } from "$shared/stores/confirm.svelte";
import ConfirmHost from "$shared/ui/ConfirmHost.svelte";
import type { ChatSession } from "$features/character/session.svelte";
import SceneSuggestion from "./SceneSuggestion.svelte";
import { changeScene } from "./changeScene";

const mocks = vi.hoisted(() => ({ open: vi.fn(), phone: { meetRequest: null as { hostId: string; phoneId: string } | null } }));
vi.mock("@lucide/svelte", () => ({ X: () => {}, ArrowRightLeft: () => {} }));
vi.mock("$features/character/library.svelte", () => ({
	library: { conversation: (id: string) => [host, phone].find(room => room.id === id) },
}));
vi.mock("$app/openConversation", () => ({ openConversation: mocks.open }));
vi.mock("$app/panel.svelte", () => ({ panel: { closeSheet: vi.fn() } }));
vi.mock("./chatPhone.svelte", () => ({ chatPhone: mocks.phone }));

const host = { id: "chat", mode: "chat" } as Conversation;
const phone = { id: "phone", mode: "phone", hostConversationId: host.id } as Conversation;

beforeEach(() => {
	vi.clearAllMocks();
	mocks.phone.meetRequest = null;
	HTMLDialogElement.prototype.showModal = function () { this.open = true; };
	HTMLDialogElement.prototype.close = function () { this.open = false; };
	render(ConfirmHost);
});
afterEach(() => {
	confirmStore.close(null);
	cleanup();
});

it("만나서 이어가기는 확정한 뒤에만 대화방에 응답을 요청한다", async () => {
	const done = changeScene(phone, host);
	expect(mocks.open).not.toHaveBeenCalled();
	await fireEvent.click(await screen.findByRole("button", { name: "장면 전환" }));
	expect(await done).toBe(true);
	expect(mocks.phone.meetRequest).toEqual({ hostId: host.id, phoneId: phone.id });
	expect(mocks.open).toHaveBeenCalledWith(host);
});

it("취소하면 응답을 요청하거나 방을 열지 않는다", async () => {
	const done = changeScene(phone, host);
	await fireEvent.click(await screen.findByRole("button", { name: "취소" }));
	expect(await done).toBe(false);
	expect(mocks.phone.meetRequest).toBeNull();
	expect(mocks.open).not.toHaveBeenCalled();
});

it("일반 대화에서 폰으로는 폰만 연다", async () => {
	expect(await changeScene(host, phone)).toBe(true);
	expect(mocks.open).toHaveBeenCalledWith(phone);
	expect(mocks.phone.meetRequest).toBeNull();
});

it("필수 입력은 공백만으로 확정할 수 없다", async () => {
	const done = promptText({ title: "이름", input: { value: "   " }, confirmLabel: "저장" });
	const button = await screen.findByRole("button", { name: "저장" });
	expect(button).toBeDisabled();
	await fireEvent.input(screen.getByRole("textbox"), { target: { value: " 유나 " } });
	await fireEvent.click(button);
	expect(await done).toBe("유나");
});

function showOffer(action: string, from = phone, to = host) {
	const session = {
		convId: from.id,
		sceneOffer: { action, conversationId: to.id },
		dismissSceneOffer: vi.fn(),
	};
	render(SceneSuggestion, { conv: from, session: session as unknown as ChatSession });
	return session;
}

it("AI 제안을 눌러도 직접 확정하기 전에는 이동하지 않는다", async () => {
	const session = showOffer("meet");
	await fireEvent.click(screen.getByRole("button", { name: /AI 제안/ }));
	const button = await screen.findByRole("button", { name: "장면 전환" });
	expect(mocks.phone.meetRequest).toBeNull();
	expect(mocks.open).not.toHaveBeenCalled();
	await fireEvent.click(button);
	expect(mocks.phone.meetRequest).toEqual({ hostId: host.id, phoneId: phone.id });
	await waitFor(() => expect(session.dismissSceneOffer).toHaveBeenCalledOnce());
	expect(mocks.open).toHaveBeenCalledWith(host);
});

it("제안을 닫으면 응답을 요청하지 않는다", async () => {
	const session = showOffer("meet");
	await fireEvent.click(screen.getByRole("button", { name: "전환 제안 닫기" }));
	expect(session.dismissSceneOffer).toHaveBeenCalledOnce();
	expect(mocks.phone.meetRequest).toBeNull();
	expect(mocks.open).not.toHaveBeenCalled();
});

it("함께 있다는 제안도 같은 대화 전환 확인을 거친다", async () => {
	showOffer("back");
	await fireEvent.click(screen.getByRole("button", { name: /AI 제안/ }));
	expect(mocks.open).not.toHaveBeenCalled();
	await fireEvent.click(await screen.findByRole("button", { name: "장면 전환" }));
	await waitFor(() => expect(mocks.open).toHaveBeenCalledWith(host));
	expect(mocks.phone.meetRequest).toEqual({ hostId: host.id, phoneId: phone.id });
});

it("제안 방향이 맞지 않으면 표시하지 않는다", () => {
	showOffer("meet", host, phone);
	expect(screen.queryByText("AI 제안")).toBeNull();
});
