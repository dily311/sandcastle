import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LibraryItemV1_Serialize as Item, StatusPanelPreviewV1 } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import PanelEditor from "./PanelEditor.svelte";

const { mockApp } = vi.hoisted(() => ({
	mockApp: {
		settings: { externalMedia: true, theme: "sky" },
		commands: {
			statusPanelPreviewV1: vi.fn<(dataJson: string, characterName: string, userName: string) => Promise<StatusPanelPreviewV1>>(),
			htmlViewV1: vi.fn(async (_html: string) => "https://sandbox.local/view"),
		},
		library: {
			save: vi.fn(async (_item: Item, _patch: { dataJson: string }) => true),
		},
	},
}));

vi.mock("$/app/state.svelte", () => ({
	useApp: () => mockApp,
}));

function makeItem(data: Record<string, unknown>): Item {
	return {
		id: "panel-1",
		kind: "status_panel",
		name: "상태창",
		scope: "global",
		scopeId: null,
		enabled: true,
		sortOrder: 0,
		dataJson: JSON.stringify(data),
		rawJson: "{}",
		createdAtMs: "1",
		updatedAtMs: "1",
		deletedAtMs: null,
	};
}

function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (reason?: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
}

beforeEach(() => {
	vi.useFakeTimers();
	mockApp.settings = { externalMedia: true, theme: "sky" };
	mockApp.commands.statusPanelPreviewV1.mockReset();
	mockApp.commands.statusPanelPreviewV1.mockResolvedValue({
		html: "<div>preview</div>",
		diagnostics: [],
		truncated: false,
	});
	mockApp.commands.htmlViewV1.mockClear();
	mockApp.library.save.mockClear();
	mockApp.library.save.mockResolvedValue(true);
});

afterEach(() => {
	cleanup();
	vi.useRealTimers();
});

describe("PanelEditor", () => {
	it("statusPanelPreviewV1을 디바운스 호출하고 status-panel Frame·진단·잘림 경고를 표시하며 지연 응답을 폐기한다", async () => {
		const slow = deferred<StatusPanelPreviewV1>();
		const fast = deferred<StatusPanelPreviewV1>();
		mockApp.commands.statusPanelPreviewV1
			.mockReturnValueOnce(slow.promise)
			.mockReturnValueOnce(fast.promise);

		const item = makeItem({
			variables: [{ key: "hp", description: "", kind: "number", default: 80, min: 0, max: 100, maxStep: null, aiRead: true, aiWrite: true }],
			template: "<div>HP {{getvar::hp}}</div>",
		});

		const { container } = render(PanelEditor, { item });
		await vi.advanceTimersByTimeAsync(180);
		expect(mockApp.commands.statusPanelPreviewV1).toHaveBeenCalledTimes(1);
		expect(mockApp.commands.statusPanelPreviewV1).toHaveBeenLastCalledWith(
			expect.stringContaining('"template":"<div>HP {{getvar::hp}}</div>"'),
			t("panel.char"),
			t("panel.user"),
		);

		// Modify template before slow response resolves → triggers second preview request
		const textarea = screen.getByLabelText(t("panel.template"));
		await fireEvent.input(textarea, { target: { value: "<div>{{#if hp}}HP {{getvar::hp}}</div>" } });
		await vi.advanceTimersByTimeAsync(180);
		expect(mockApp.commands.statusPanelPreviewV1).toHaveBeenCalledTimes(2);

		// Newer request resolves first with diagnostics + truncated + external URL attempt
		fast.resolve({
			html: '<p>NEW_PREVIEW</p><img src="https://evil.test/leak.png">',
			diagnostics: [
				{ code: "unclosed_block", severity: "error", startByte: 5, endByte: 15 },
				{ code: "gauge_context", severity: "warning", startByte: 16, endByte: 24 },
				{ code: "custom_code", severity: "warning", startByte: 25, endByte: 30 },
			],
			truncated: true,
		});
		await Promise.resolve();
		await vi.advanceTimersByTimeAsync(0);

		const iframe = container.querySelector("iframe");
		expect(iframe).not.toBeNull();
		expect(iframe?.getAttribute("sandbox")).toBe("allow-same-origin");
		expect(iframe?.getAttribute("src")).toBeNull();
		const srcdoc = iframe?.getAttribute("srcdoc") ?? "";
		expect(srcdoc).toContain("NEW_PREVIEW");
		expect(srcdoc).not.toContain("https://evil.test");
		expect(mockApp.commands.htmlViewV1).not.toHaveBeenCalled();

		expect(screen.getByText(t("panel.previewTruncated"))).toBeInTheDocument();
		expect(screen.getByText(t("panel.diagTitle", { count: "3" }))).toBeInTheDocument();
		expect(screen.getByText(t("panel.diag.unclosed_block"))).toBeInTheDocument();
		expect(screen.getByText(t("panel.diag.gauge_invalid_context"))).toBeInTheDocument();
		expect(screen.getByText(t("panel.diag.unknown", { code: "custom_code" }))).toBeInTheDocument();

		// Late stale response from request #1 resolves → must be discarded
		slow.resolve({
			html: "<p>STALE_PREVIEW</p>",
			diagnostics: [],
			truncated: false,
		});
		await Promise.resolve();
		await vi.advanceTimersByTimeAsync(0);
		expect(container.querySelector("iframe")?.getAttribute("srcdoc")).toContain("NEW_PREVIEW");
		expect(container.querySelector("iframe")?.getAttribute("srcdoc")).not.toContain("STALE_PREVIEW");
	});

	it("저장 시 bridges·conversionId·conversionFingerprint·updateMode를 보존하고 브리지 관리 배지를 표시한다", async () => {
		const bridges = [
			{
				id: "bridge-1",
				sourceItemId: "regex-1",
				sourceHash: "abc123",
				findRegex: "/HP:(\\d+)/",
				trimStrings: [],
				substituteRegex: "none",
				captures: [{ groupIndex: 1, key: "hp" }],
				stripMatch: true,
			},
		];
		const item = makeItem({
			bridges,
			conversionId: "conv-42",
			conversionFingerprint: "fp-999",
			variables: [
				{ key: "hp", description: "체력", kind: "number", default: 50, min: 0, max: 100, maxStep: 10, aiRead: true, aiWrite: true, updateMode: "regex_bridge" },
				{ key: "mood", description: "기분", kind: "text", default: "평온", min: null, max: null, maxStep: null, aiRead: true, aiWrite: true, updateMode: "native" },
			],
			template: "<div>{{getvar::hp}}</div>",
		});

		render(PanelEditor, { item });

		// Subtle badge shown only for regex_bridge variable
		expect(screen.getAllByText(t("panel.bridgeManaged"))).toHaveLength(1);

		const textarea = screen.getByLabelText(t("panel.template"));
		await fireEvent.input(textarea, { target: { value: "<div>{{getvar::hp}} / {{getvar::mood}}</div>" } });
		await vi.advanceTimersByTimeAsync(800);

		expect(mockApp.library.save).toHaveBeenCalledTimes(1);
		const savedJson = mockApp.library.save.mock.calls[0][1].dataJson;
		const parsed = JSON.parse(savedJson);
		expect(parsed.bridges).toEqual(bridges);
		expect(parsed.conversionId).toBe("conv-42");
		expect(parsed.conversionFingerprint).toBe("fp-999");
		expect(parsed.variables[0].updateMode).toBe("regex_bridge");
		expect(parsed.variables[1].updateMode).toBe("native");
	});

	it("boolean 변수의 초깃값은 Select(미설정/true/false)로 편집하며 미설정 시 null을 유지한다", async () => {
		const item = makeItem({
			variables: [{ key: "awake", description: "", kind: "boolean", default: null, min: null, max: null, maxStep: null, aiRead: true, aiWrite: true }],
			template: "",
		});

		render(PanelEditor, { item });
		const select = screen.getByLabelText(t("panel.first"));
		expect(select.tagName).toBe("SELECT");

		const options = [...select.querySelectorAll("option")].map(o => ({ value: o.getAttribute("value"), text: o.textContent }));
		expect(options).toEqual([
			{ value: "", text: t("panel.boolUnset") },
			{ value: "true", text: t("panel.boolTrue") },
			{ value: "false", text: t("panel.boolFalse") },
		]);

		await fireEvent.change(select, { target: { value: "true" } });
		await vi.advanceTimersByTimeAsync(800);
		expect(JSON.parse(mockApp.library.save.mock.calls.at(-1)![1].dataJson).variables[0].default).toBe(true);

		await fireEvent.change(select, { target: { value: "false" } });
		await vi.advanceTimersByTimeAsync(800);
		expect(JSON.parse(mockApp.library.save.mock.calls.at(-1)![1].dataJson).variables[0].default).toBe(false);

		await fireEvent.change(select, { target: { value: "" } });
		await vi.advanceTimersByTimeAsync(800);
		expect(JSON.parse(mockApp.library.save.mock.calls.at(-1)![1].dataJson).variables[0].default).toBeNull();
	});

	it("기본 모양 생성과 문법 삽입 도우미 버튼이 올바른 템플릿을 만든다", async () => {
		const item = makeItem({
			variables: [
				{ key: "hp", description: "", kind: "number", default: 60, min: 0, max: 100, maxStep: null, aiRead: true, aiWrite: true },
				{ key: "is awake", description: "", kind: "boolean", default: true, min: null, max: null, maxStep: null, aiRead: true, aiWrite: true },
				{ key: "memo", description: "", kind: "text", default: "ok", min: null, max: null, maxStep: null, aiRead: true, aiWrite: true },
			],
			template: "",
		});

		render(PanelEditor, { item });
		expect(screen.getByText(t("panel.templateSyntaxHelp"))).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("button", { name: t("panel.example") }));
		const textarea = screen.getByLabelText(t("panel.template")) as HTMLTextAreaElement;
		expect(textarea.value).toContain("{{gauge::hp}}");
		expect(textarea.value).toContain("{{percent::hp}}%");
		expect(textarea.value).toContain('{{#if getvar::"is awake"}}');
		expect(textarea.value).toContain("{{getvar::memo}}");

		// Quick-insert helpers
		await fireEvent.input(textarea, { target: { value: "" } });
		await fireEvent.click(screen.getByRole("button", { name: t("panel.insertIf") }));
		await fireEvent.click(screen.getByRole("button", { name: t("panel.insertGauge") }));
		await fireEvent.click(screen.getByRole("button", { name: t("panel.insertPercent") }));
		await waitFor(() => {
			expect(textarea.value).toContain("{{#if hp}}...{{else}}...{{/if}}");
			expect(textarea.value).toContain("{{gauge::hp}}");
			expect(textarea.value).toContain("{{percent::hp}}%");
		});
	});
});
