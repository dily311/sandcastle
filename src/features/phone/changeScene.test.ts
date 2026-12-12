import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Conversation } from "$features/character/library.svelte";
import { confirmStore, promptText } from "$shared/stores/confirm.svelte";
import ConfirmHost from "$shared/ui/ConfirmHost.svelte";
import type { ChatSession } from "$features/character/session.svelte";
import SceneSuggestion from "./SceneSuggestion.svelte";
import { changeScene } from "./changeScene";

const mocks = vi.hoisted(() => ({ transition: vi.fn(), open: vi.fn() }));
vi.mock("@lucide/svelte", () => ({ X: () => {}, ArrowRightLeft: () => {} }));
vi.mock("$features/character/library.svelte", () => ({
	library: { conversation: (id: string) => [host, phone].find(room => room.id === id) },
}));
vi.mock("$app/openConversation", () => ({ openConversation: mocks.open }));
vi.mock("$app/panel.svelte", () => ({ panel: { closeSheet: vi.fn() } }));
vi.mock("$shared/ipc/client", () => ({ call: async () => {}, commands: { timelineTransition: mocks.transition } }));
vi.mock("$shared/stores/toast.svelte", () => ({ toasts: { success: vi.fn() } }));

const host = { id: "chat", mode: "chat" } as Conversation;
const phone = { id: "phone", mode: "phone", hostConversationId: host.id } as Conversation;

beforeEach(() => {
	vi.clearAllMocks();
	HTMLDialogElement.prototype.showModal = function () { this.open = true; };
	HTMLDialogElement.prototype.close = function () { this.open = false; };
	render(ConfirmHost);
});
afterEach(() => {
	confirmStore.close(null);
	cleanup();
});

it.each([[phone, host], [host, phone]])("상황 없이 전환한다 %o", async (from, to) => {
	const done = changeScene(from, to);
	const button = await screen.findByRole("button", { name: "장면 전환" });
	expect(button).toBeEnabled();
	await fireEvent.click(button);
	expect(await done).toBe(true);
	expect(mocks.transition).toHaveBeenCalledWith(from.id, to.id, "", expect.any(String));
	expect(mocks.open).toHaveBeenCalledWith(to);
});

it("취소하면 전환을 기록하거나 방을 열지 않는다", async () => {
	const done = changeScene(phone, host);
	await fireEvent.click(await screen.findByRole("button", { name: "취소" }));
	expect(await done).toBe(false);
	expect(mocks.transition).not.toHaveBeenCalled();
	expect(mocks.open).not.toHaveBeenCalled();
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
	await fireEvent.click(screen.getByRole("button", { name: /만나서 이어가기/ }));
	const button = await screen.findByRole("button", { name: "장면 전환" });
	expect(mocks.transition).not.toHaveBeenCalled();
	expect(mocks.open).not.toHaveBeenCalled();
	await fireEvent.input(screen.getByRole("textbox"), { target: { value: " 역에서 만남 " } });
	await fireEvent.click(button);
	expect(mocks.transition).toHaveBeenCalledWith(phone.id, host.id, "역에서 만남", expect.any(String));
	await waitFor(() => expect(session.dismissSceneOffer).toHaveBeenCalledOnce());
	expect(mocks.open).toHaveBeenCalledWith(host);
});

it("문자 전환 제안은 닫아도 기록이 생기지 않는다", async () => {
	const session = showOffer("text", host, phone);
	await fireEvent.click(screen.getByRole("button", { name: "전환 제안 닫기" }));
	expect(session.dismissSceneOffer).toHaveBeenCalledOnce();
	expect(mocks.transition).not.toHaveBeenCalled();
	expect(mocks.open).not.toHaveBeenCalled();
});

it("일반 대화 복귀 제안은 화면만 연다", async () => {
	showOffer("back");
	await fireEvent.click(screen.getByRole("button", { name: /일반 대화로 돌아가기/ }));
	expect(mocks.open).toHaveBeenCalledWith(host);
	expect(mocks.transition).not.toHaveBeenCalled();
});

it("제안 방향이 맞지 않으면 표시하지 않는다", () => {
	showOffer("text");
	expect(screen.queryByText("AI 제안")).toBeNull();
});
