import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RegexBridgePlanV1_Serialize, RegexConvertInputV1, RegexConvertResultV1, StatusPanelPreviewV1 } from "$/lib/bindings";
import { toasts } from "$/ui/notices.svelte";
import RegexBridgeDialog from "./RegexBridgeDialog.svelte";

const { mockApp } = vi.hoisted(() => ({
	mockApp: {
		settings: { externalMedia: true, theme: "sky" },
		commands: {
			htmlViewV1: vi.fn(async () => "https://sandbox.local/view"),
			regexAnalyzeStatusPanelV1: vi.fn<(itemId: string, scriptIndex: number, sampleText: string | null) => Promise<RegexBridgePlanV1_Serialize>>(),
			statusPanelPreviewV1: vi.fn<(dataJson: string, characterName: string, userName: string) => Promise<StatusPanelPreviewV1>>(),
			regexConvertToStatusPanelV1: vi.fn<(input: RegexConvertInputV1) => Promise<RegexConvertResultV1>>(),
		},
		library: {
			load: vi.fn(async () => {}),
			get: vi.fn(() => undefined),
			save: vi.fn(async () => null),
		},
		touch: vi.fn(),
	},
}));

vi.mock("$/app/state.svelte", () => ({
	useApp: () => mockApp,
}));

function makePlan(overrides: Partial<RegexBridgePlanV1_Serialize> = {}): RegexBridgePlanV1_Serialize {
	return {
		itemId: "regex-item-1",
		scriptIndex: 0,
		sourceHash: "hash-v1",
		name: "호감도 상태창",
		markdownOnly: true,
		promptOnly: false,
		eligibility: "review_required",
		warnings: ["stripped_script", "prompt_overlap_hint"],
		panelJson: JSON.stringify({
			variables: [
				{
					key: "hp",
					description: "",
					kind: "number",
					default: 80,
					min: 0,
					max: 100,
					maxStep: null,
					aiRead: true,
					aiWrite: true,
					updateMode: "regex_bridge",
				},
			],
			template: "<div>HP: {{getvar::hp}}</div>",
			bridges: [
				{
					id: "script-1",
					findRegex: "/\\[HP:(\\d+)\\]/",
					trimStrings: [],
					substituteRegex: "none",
					captures: [{ groupIndex: 1, key: "hp" }],
					stripMatch: true,
				},
			],
		}),
		sample: null,
		...overrides,
	};
}

beforeEach(() => {
	mockApp.commands.htmlViewV1.mockClear();
	mockApp.commands.regexAnalyzeStatusPanelV1.mockReset();
	mockApp.commands.statusPanelPreviewV1.mockReset();
	mockApp.commands.regexConvertToStatusPanelV1.mockReset();
	mockApp.library.load.mockReset().mockResolvedValue(undefined);
	mockApp.library.get.mockReset().mockReturnValue(undefined);
	mockApp.library.save.mockReset().mockResolvedValue(null);
	mockApp.touch.mockReset();
	toasts.length = 0;

	mockApp.commands.regexAnalyzeStatusPanelV1.mockResolvedValue(makePlan());
	mockApp.commands.statusPanelPreviewV1.mockResolvedValue({
		html: "<div>HP: 80</div>",
		diagnostics: [],
		truncated: false,
	});
	mockApp.commands.regexConvertToStatusPanelV1.mockImplementation(async input => ({
		panelItemId: "panel-1",
		sourceItemId: input.sourceItemId,
		scriptIndex: input.scriptIndex,
		conversionId: input.conversionId,
	}));
});

afterEach(() => {
	cleanup();
	toasts.length = 0;
});

describe("RegexBridgeDialog", () => {
	it("분석 결과·경고·status-panel 격리 미리보기를 렌더링하고 화면용 정규식의 disableOriginal 기본값을 스마트하게 설정한다", async () => {
		const { container } = render(RegexBridgeDialog, {
			itemId: "regex-item-1",
			scriptIndex: 0,
			onclose: vi.fn(),
		});

		expect(await screen.findByText("검토 필요")).toBeInTheDocument();
		expect(screen.getByText("템플릿의 <script> 태그가 제거되었습니다.")).toBeInTheDocument();
		expect(screen.getByText("원본 카드 프롬프트·로어북에 상태창 출력 지시가 남아 있을 수 있습니다.")).toBeInTheDocument();

		// Display-only regex in bridge mode defaults disableOriginal to false and shows keepDisplayHint.
		const disableSwitch = screen.getByRole("switch", { name: "변환 후 기존 정규식 끄기" });
		expect(disableSwitch).not.toBeChecked();
		expect(screen.getByText(/화면용 정규식을 켜 두면 이전 메시지의 상태창 표시가 유지됩니다/)).toBeInTheDocument();

		// Preview iframe uses status-panel strict srcdoc without htmlViewV1 even with externalMedia=true.
		await waitFor(() => {
			const iframe = container.querySelector("iframe");
			expect(iframe).not.toBeNull();
			expect(iframe?.getAttribute("sandbox")).toBe("allow-same-origin");
			expect(iframe?.getAttribute("srcdoc")).toContain("HP: 80");
			expect(iframe?.getAttribute("srcdoc")).toContain("default-src 'none'");
		});
		expect(mockApp.commands.htmlViewV1).not.toHaveBeenCalled();

		// Switching to pure mode flips disableOriginal default to true and hides keepDisplayHint.
		await fireEvent.click(screen.getByLabelText(/순수 상태창으로 전환/));
		expect(disableSwitch).toBeChecked();
		expect(screen.queryByText(/화면용 정규식을 켜 두면/)).toBeNull();
	});

	it("변수 이름을 바꾸면 bridges captures가 동기화되어 regexConvertToStatusPanelV1로 전달된다", async () => {
		const onclose = vi.fn();
		const onconverted = vi.fn();
		render(RegexBridgeDialog, {
			itemId: "regex-item-1",
			scriptIndex: 2,
			onclose,
			onconverted,
		});

		const nameInput = await screen.findByLabelText("이름");
		await fireEvent.input(nameInput, { target: { value: "체력" } });

		await fireEvent.click(screen.getByRole("button", { name: "상태창 만들기" }));

		await waitFor(() => expect(mockApp.commands.regexConvertToStatusPanelV1).toHaveBeenCalledTimes(1));
		const sent = mockApp.commands.regexConvertToStatusPanelV1.mock.calls[0][0];
		expect(sent.sourceItemId).toBe("regex-item-1");
		expect(sent.scriptIndex).toBe(2);
		expect(sent.expectedSourceHash).toBe("hash-v1");
		expect(sent.mode).toBe("bridge");
		expect(sent.disableOriginal).toBe(false);
		expect(sent.conversionId).toBeTruthy();

		const parsedPanel = JSON.parse(sent.panelJson) as {
			variables: { key: string; updateMode: string }[];
			bridges: { captures: { groupIndex: number; key: string }[] }[];
		};
		expect(parsedPanel.variables[0].key).toBe("체력");
		expect(parsedPanel.variables[0].updateMode).toBe("regex_bridge");
		expect(parsedPanel.bridges[0].captures).toEqual([{ groupIndex: 1, key: "체력" }]);

		expect(mockApp.library.load).toHaveBeenCalledTimes(1);
		expect(mockApp.touch).toHaveBeenCalledTimes(1);
		expect(onconverted).toHaveBeenCalledWith({
			panelItemId: "panel-1",
			sourceItemId: "regex-item-1",
			scriptIndex: 2,
			conversionId: sent.conversionId,
		});
		expect(onclose).toHaveBeenCalledTimes(1);
	});

	it("샘플 응답 입력 시 캡처 결과와 남은 본문을 보여 준다", async () => {
		mockApp.commands.regexAnalyzeStatusPanelV1.mockImplementation(async (_id, _idx, sampleText) =>
			makePlan({
				sample: sampleText
					? {
							cleanBody: "안녕!",
							effects: [{ key: "hp", valueJson: "65" }],
							removedSpans: [{ startByte: 0, endByte: 8 }],
						}
					: null,
			}),
		);

		render(RegexBridgeDialog, {
			itemId: "regex-item-1",
			scriptIndex: 0,
			onclose: vi.fn(),
		});

		const sampleField = await screen.findByLabelText("샘플 응답으로 시험");
		await fireEvent.input(sampleField, { target: { value: "[HP:65] 안녕!" } });

		expect(await screen.findByText("추출될 변수")).toBeInTheDocument();
		expect(screen.getByText("65")).toBeInTheDocument();
		expect(screen.getByText("안녕!")).toBeInTheDocument();
	});

	it("CONFLICT 응답 시 다시 분석하고 stale 안내를 띄운다", async () => {
		mockApp.commands.regexAnalyzeStatusPanelV1
			.mockResolvedValueOnce(makePlan({ sourceHash: "hash-v1" }))
			.mockResolvedValueOnce(makePlan({ sourceHash: "hash-v2" }));
		mockApp.commands.regexConvertToStatusPanelV1
			.mockRejectedValueOnce({ code: "CONFLICT", message: "CONFLICT" })
			.mockImplementationOnce(async input => ({
				panelItemId: "panel-2",
				sourceItemId: input.sourceItemId,
				scriptIndex: input.scriptIndex,
				conversionId: input.conversionId,
			}));

		const onclose = vi.fn();
		render(RegexBridgeDialog, {
			itemId: "regex-item-1",
			scriptIndex: 0,
			onclose,
		});

		const submit = await screen.findByRole("button", { name: "상태창 만들기" });
		await fireEvent.click(submit);

		expect(await screen.findByText(/원본 정규식이 바뀌어 다시 분석했습니다/)).toBeInTheDocument();
		expect(onclose).not.toHaveBeenCalled();

		const firstCall = mockApp.commands.regexConvertToStatusPanelV1.mock.calls[0][0];
		await fireEvent.click(screen.getByRole("button", { name: "상태창 만들기" }));

		await waitFor(() => expect(mockApp.commands.regexConvertToStatusPanelV1).toHaveBeenCalledTimes(2));
		const secondCall = mockApp.commands.regexConvertToStatusPanelV1.mock.calls[1][0];
		expect(secondCall.expectedSourceHash).toBe("hash-v2");
		expect(secondCall.conversionId).not.toBe(firstCall.conversionId);
		expect(onclose).toHaveBeenCalledTimes(1);
	});

	it("template_only나 macro_mode_raw에서는 브리지 모드를 비활성화하고 순수 상태창 모드와 원본 끄기를 기본 선택한다", async () => {
		mockApp.commands.regexAnalyzeStatusPanelV1.mockResolvedValueOnce(
			makePlan({
				eligibility: "template_only",
				warnings: ["macro_mode_raw"],
				panelJson: JSON.stringify({
					variables: [
						{
							key: "mood",
							description: "",
							kind: "text",
							default: "맑음",
							min: null,
							max: null,
							maxStep: null,
							aiRead: true,
							aiWrite: true,
							updateMode: "native",
						},
					],
					template: "<div>{{getvar::mood}}</div>",
					bridges: [],
				}),
			}),
		);

		render(RegexBridgeDialog, {
			itemId: "regex-item-1",
			scriptIndex: 0,
			onclose: vi.fn(),
		});

		expect(await screen.findByText("템플릿만 변환")).toBeInTheDocument();
		const bridgeRadio = screen.getByLabelText(/자동 연동 브리지/);
		const pureRadio = screen.getByLabelText(/순수 상태창으로 전환/);
		expect(bridgeRadio).toBeDisabled();
		expect(pureRadio).toBeChecked();
		expect(screen.getByRole("switch", { name: "변환 후 기존 정규식 끄기" })).toBeChecked();
	});

	it("동일 내용 재시도에서는 같은 conversionId를 유지한다", async () => {
		mockApp.commands.regexConvertToStatusPanelV1
			.mockRejectedValueOnce(new Error("transient"))
			.mockImplementationOnce(async input => ({
				panelItemId: "panel-retry",
				sourceItemId: input.sourceItemId,
				scriptIndex: input.scriptIndex,
				conversionId: input.conversionId,
			}));

		render(RegexBridgeDialog, {
			itemId: "regex-item-1",
			scriptIndex: 0,
			onclose: vi.fn(),
		});

		const submit = await screen.findByRole("button", { name: "상태창 만들기" });
		await fireEvent.click(submit);
		await waitFor(() => expect(mockApp.commands.regexConvertToStatusPanelV1).toHaveBeenCalledTimes(1));

		await fireEvent.click(submit);
		await waitFor(() => expect(mockApp.commands.regexConvertToStatusPanelV1).toHaveBeenCalledTimes(2));

		const firstId = mockApp.commands.regexConvertToStatusPanelV1.mock.calls[0][0].conversionId;
		const secondId = mockApp.commands.regexConvertToStatusPanelV1.mock.calls[1][0].conversionId;
		expect(secondId).toBe(firstId);
	});
});
