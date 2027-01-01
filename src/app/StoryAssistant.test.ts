import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import App from "./App.svelte";

afterEach(cleanup);

async function openAssistant(memoryOff = false) {
	localStorage.clear();
	history.replaceState(null, "", "#/story/story-root");
	const transport = createMockTransport();
	const commands = transport.commands;
	if (memoryOff) await commands.appSettingsSetV1({ memoryModel: { profileId: "", model: "" } });
	const { seq } = await commands.storyAppendEventV1({
		storyId: "story-root", channel: "scene", kind: "user", body: "bookstore appointment", audienceIds: ["person-me"],
	});
	const start = vi.spyOn(commands, "storyAssistantStartV1");
	const clear = vi.spyOn(commands, "storyAssistantClearV1");
	const search = vi.spyOn(commands, "storyAssistantSearchV1");
	render(App, { transport });
	const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 15000 }));
	await fireEvent.click(await side.findByRole("tab", { name: "기억" }));
	await fireEvent.click(await side.findByRole("button", { name: "이야기 도우미" }));
	const main = within(screen.getByRole("main"));
	await fireEvent.input(await main.findByLabelText("기준 메시지 번호(seq) 입력"), { target: { value: seq } });
	await fireEvent.click(main.getByRole("button", { name: "기준 설정" }));
	const query = main.getByLabelText("궁금한 내용이나 찾을 단어를 입력하세요");
	await fireEvent.input(query, { target: { value: "appointment" } });
	const find = () => fireEvent.click(main.getByRole("button", { name: "찾기" }));
	return { seq, commands, start, clear, search, main, query, find };
}

it("도우미는 전송을 선택한 뒤 한 번만 요청하고 나중에 끝난 작업의 답변을 표시한다", async () => {
	const { seq, start, main, find } = await openAssistant();
	await find();
	const send = await main.findByRole("button", { name: "AI에게 물어보기" });
	expect(main.getByText("Mock · mock-model")).toBeInTheDocument();
	expect(start).not.toHaveBeenCalled();
	await fireEvent.click(send);
	expect(start).toHaveBeenCalledTimes(1);
	expect(start.mock.calls[0][0]).toMatchObject({ cutoffSeq: seq, selectedEvidenceIds: ["E1"], expectedEstimatedMicrousd: "1200" });
	expect(await main.findByRole("heading", { name: "근거 기반 답변" })).toBeInTheDocument();
	expect(start).toHaveBeenCalledTimes(1);
});

it("기억 모델 없이 원문만 찾고 출처를 보는 중에 분기를 바꾸면 세션을 닫는다", async () => {
	const { seq, start, clear, search, main, find } = await openAssistant(true);
	await fireEvent.click(main.getByLabelText("기억도 함께 찾기"));
	await find();
	const jump = await main.findByRole("button", { name: "원문 보기" });
	expect(search.mock.calls[0][0]).toMatchObject({ storyId: "story-root", cutoffSeq: seq, includeMemories: false });
	expect(main.queryByRole("button", { name: "AI에게 물어보기" })).toBeNull();
	await fireEvent.click(jump);
	await main.findByRole("button", { name: "도우미로 돌아가기" });
	expect(clear).not.toHaveBeenCalled();
	location.hash = "#/story/story-fork-b";
	await waitFor(() => expect(clear).toHaveBeenCalledWith(search.mock.calls[0][0].sessionId));
	expect(start).not.toHaveBeenCalled();
});

it("발췌 제외 견적이 실패하면 기존 견적으로 전송할 수 없다", async () => {
	const { commands, main, find, start } = await openAssistant();
	await find();
	await main.findByRole("button", { name: "AI에게 물어보기" });
	vi.spyOn(commands, "storyAssistantPreviewV1").mockRejectedValueOnce({ code: "STALE_PREVIEW" });
	await fireEvent.click(main.getByRole("checkbox", { name: "[E1]" }));
	await main.findByRole("alert");
	expect(main.queryByRole("button", { name: "AI에게 물어보기" })).toBeNull();
	expect(start).not.toHaveBeenCalled();
});
