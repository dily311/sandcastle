import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";
import App from "../App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
});

afterEach(() => {
	cleanup();
	toasts.length = 0;
});

async function openScriptsPanel(transport = createMockTransport()) {
	render(App, { transport });
	const aside = await screen.findByRole("complementary", { name: "이야기 정보" });
	const tab = within(aside).getByRole("tab", { name: "자동 스크립트" });
	await fireEvent.click(tab);
	await within(aside).findByRole("heading", { name: "스토리 자동 스크립트" });
	return { aside, transport };
}

describe("스토리 자동 스크립트 패널 (FE-2)", () => {
	it("개요의 관리 버튼으로 자동 스크립트 탭으로 이동할 수 있다", async () => {
		render(App, { transport: createMockTransport() });
		const aside = await screen.findByRole("complementary", { name: "이야기 정보" });
		const btn = await within(aside).findByRole("button", { name: "자동 스크립트 관리" });
		await fireEvent.click(btn);
		expect(await within(aside).findByRole("heading", { name: "스토리 자동 스크립트" })).toBeInTheDocument();
		expect(await within(aside).findByText("등록된 자동 스크립트가 없습니다")).toBeInTheDocument();
	});

	it("예시 규칙 추가, 이 기기 승인(TOCTOU 해시 포함), 일시 정지, 편집·시험 실행·재승인, 삭제 흐름이 동작한다", async () => {
		const transport = createMockTransport();
		const approveSpy = vi.spyOn(transport.commands, "userScriptSetApprovalV1");
		const pauseSpy = vi.spyOn(transport.commands, "userScriptSetStoryPauseV1");
		const testRunSpy = vi.spyOn(transport.commands, "userScriptTestRunV1");

		const { aside } = await openScriptsPanel(transport);

		// 1. Add starter script → unapproved/needs re-approval
		await fireEvent.click(within(aside).getByRole("button", { name: "하루 한 번 체력 회복 예시" }));
		expect(await within(aside).findByText("재승인 필요")).toBeInTheDocument();

		// 2. Approve on this device → passes expectedSha256
		await fireEvent.click(within(aside).getByRole("button", { name: "이 기기에서 승인" }));
		expect(await within(aside).findByText("이 기기에서 승인됨")).toBeInTheDocument();
		expect(approveSpy).toHaveBeenCalledWith(
			expect.objectContaining({
				storyId: "story-root",
				approve: true,
				expectedSha256: expect.stringMatching(/^[0-9a-f]{64}$/),
			}),
		);

		// 3. Toggle story-wide pause switch
		const pauseSwitch = within(aside).getByRole("switch", { name: "이 이야기 자동 스크립트 일시 정지" });
		await fireEvent.click(pauseSwitch);
		await waitFor(() => {
			expect(pauseSpy).toHaveBeenCalledWith(
				expect.objectContaining({
					storyId: "story-root",
					paused: true,
				}),
			);
		});

		// 4. Open editor, verify validation guards + 0-write test run + edit resets approval
		await fireEvent.click(within(aside).getByRole("button", { name: "자동 스크립트 편집" }));
		const dialog = await screen.findByRole("dialog", { name: "자동 스크립트 편집" });

		const channelsInput = within(dialog).getByLabelText("대상 채널 (쉼표 구분, notice:* 불가)");
		await fireEvent.input(channelsInput, { target: { value: "notice:scene" } });
		expect(within(dialog).getByRole("alert")).toHaveTextContent("notice:* 내부 채널은 선택할 수 없습니다.");
		expect(within(dialog).getByRole("button", { name: "저장" })).toBeDisabled();

		await fireEvent.input(channelsInput, { target: { value: "scene" } });
		const watchInput = within(dialog).getByLabelText("감시 변수 (readVars에 포함 필수)");
		await fireEvent.input(watchInput, { target: { value: "마력" } });
		expect(within(dialog).getByRole("alert")).toHaveTextContent("감시 변수는 읽기 허용 변수 안에 포함되어야 합니다.");
		expect(within(dialog).getByRole("button", { name: "저장" })).toBeDisabled();

		await fireEvent.input(watchInput, { target: { value: "" } });

		// Run test run preview
		const varsInput = within(dialog).getByLabelText("가상 변수 JSON (선택)");
		await fireEvent.input(varsInput, { target: { value: '{"체력": 40}' } });
		await fireEvent.click(within(dialog).getByRole("button", { name: "시험 실행" }));
		const preview = await within(dialog).findByTestId("script-test-preview");
		expect(preview).toHaveTextContent("체력");
		expect(preview).toHaveTextContent("40 → 80");
		expect(testRunSpy).toHaveBeenCalledTimes(1);

		// Modify code and save → approval resets to 재승인 필요
		const codeArea = within(dialog).getByLabelText("코드");
		await fireEvent.input(codeArea, {
			target: { value: "/getvar 체력 | /add {{pipe}} 40 | /min {{pipe}} 99 | /setvar key=체력 {{pipe}}" },
		});
		await fireEvent.click(within(dialog).getByRole("button", { name: "저장" }));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "자동 스크립트 편집" })).toBeNull());
		expect(await within(aside).findByText("재승인 필요")).toBeInTheDocument();

		// 5. Delete → returns to empty state
		await fireEvent.click(within(aside).getByRole("button", { name: "삭제" }));
		expect(await within(aside).findByText("등록된 자동 스크립트가 없습니다")).toBeInTheDocument();
	});

	it("수동 실행 훅이 있는 규칙은 승인 후 바로 실행할 수 있고 최근 실행 기록에 표시된다", async () => {
		const transport = createMockTransport();
		const manualSpy = vi.spyOn(transport.commands, "userScriptRunManualV1");
		const { aside } = await openScriptsPanel(transport);

		await fireEvent.click(within(aside).getByRole("button", { name: "새 규칙" }));
		const dialog = await screen.findByRole("dialog", { name: "새 자동 스크립트" });
		await fireEvent.input(within(dialog).getByLabelText("이름"), { target: { value: "수동 회복" } });
		await fireEvent.click(within(dialog).getByLabelText("수동 실행"));
		await fireEvent.input(within(dialog).getByLabelText("코드"), { target: { value: "/echo ok" } });
		await fireEvent.click(within(dialog).getByRole("button", { name: "저장" }));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "새 자동 스크립트" })).toBeNull());

		// Not approved yet → Run now button hidden
		expect(within(aside).queryByRole("button", { name: "지금 실행" })).toBeNull();

		// Approve → Run now button appears
		await fireEvent.click(within(aside).getByRole("button", { name: "이 기기에서 승인" }));
		const runNow = await within(aside).findByRole("button", { name: "지금 실행" });
		await fireEvent.click(runNow);

		await waitFor(() => expect(manualSpy).toHaveBeenCalledTimes(1));
		const runsSection = within(aside).getByRole("region", { name: "최근 실행 기록" });
		expect(await within(runsSection).findByText("ok")).toBeInTheDocument();
		expect(within(runsSection).getByText("수동 실행")).toBeInTheDocument();
	});
});
