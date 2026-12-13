import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import "$/lib/utils/i18n";
import type { AiCallLog_Serialize, LintSetting_Serialize, TaskHistoryItem_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { appSetting } from "$shared/stores/appSetting.svelte";
import { logs } from "$shared/stores/log.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import ActivitySection from "./ActivitySection.svelte";
import LintSection from "./LintSection.svelte";
import LogSection from "./LogSection.svelte";

function lintSetting(patch: Partial<LintSetting_Serialize> = {}): LintSetting_Serialize {
	return {
		enabled: false,
		unclosed: "off",
		repeat: "off",
		stuck: "off",
		impersonate: "off",
		banned: "off",
		bannedWords: [],
		straightQuotes: false,
		normalizeEllipsis: false,
		normalizeMarkdown: false,
		trimEmphasisSpaces: false,
		normalizeWhitespace: false,
		reasoning: "off",
		...patch,
	};
}

function task(id: string, runBy: "user" | "auto", patch: Partial<TaskHistoryItem_Serialize> = {}): TaskHistoryItem_Serialize {
	return {
		id,
		taskType: runBy === "auto" ? "memory.diary" : "scene",
		story: "story-1",
		status: "completed",
		errorMessage: null,
		startedAt: 1_000,
		finishedAt: 2_500,
		calls: 1,
		model: "gemini-test",
		inputTokens: 120,
		outputTokens: 40,
		costUsd: 0.001,
		estimated: false,
		createdAt: Date.now(),
		runBy,
		...patch,
	};
}

describe("lint, activity and log settings", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		appSetting.reset();
		logs.clear();
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("lint rules stay hidden until lint is on, and each switch saves only its own field", async () => {
		let setting = lintSetting();
		mock = installInvokeMock((cmd, args) => {
			if (cmd === "get_lint_setting") return setting;
			if (cmd === "update_lint_setting") {
				setting = { ...setting, ...(args?.patch as Partial<LintSetting_Serialize>) };
				return setting;
			}
			return null;
		});

		render(LintSection);
		const enable = await screen.findByRole("switch", { name: "메시지 검사 켜기" });
		expect(screen.queryByRole("switch", { name: "반복된 문단" })).toBeNull();

		await fireEvent.click(enable);
		await waitFor(() => expect(screen.getByRole("switch", { name: "반복된 문단" })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("switch", { name: "반복된 문단" }));

		const patches = mock.calls.filter((c) => c.cmd === "update_lint_setting").map((c) => c.args?.patch);
		await waitFor(() => expect(patches).toContainEqual({ repeat: "fix" }));
		expect(patches[0]).toEqual({ enabled: true });
	});

	it("activity separates automatic calls and shows the sent and received text of a logged call", async () => {
		const callLog: AiCallLog_Serialize = {
			id: 1,
			taskId: "diary-1",
			profileId: "p",
			requestJson: JSON.stringify({ messages: [{ role: "User", content: "서점 앞에 섰다." }] }),
			responseText: "Yuna wrote about the bookstore.",
			finishReason: "stop",
			error: null,
			durationMs: 1500,
			model: "gemini-test",
			inputTokens: 120,
			outputTokens: 40,
			costUsd: 0.001,
			estimated: false,
			createdAt: Date.now(),
		};
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "list_active_tasks":
					return [task("running-1", "user", { status: "running", finishedAt: null })];
				case "list_task_history":
					return [task("diary-1", "auto"), task("scene-1", "user")];
				case "list_ai_call_log_tasks":
					return ["diary-1"];
				case "get_ai_call_logs":
					return [callLog];
				case "get_app_setting":
					return { aiCallLog: true };
				default:
					return null;
			}
		});

		render(ActivitySection);
		await screen.findByRole("button", { name: /중지|멈추기|정지/ });

		await fireEvent.click(screen.getByRole("radio", { name: /자동 1/ }));
		const rows = await screen.findAllByRole("button", { expanded: false });
		expect(rows).toHaveLength(1);
		expect(within(rows[0]).getByText("일기")).toBeInTheDocument();

		await fireEvent.click(rows[0]);
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "get_ai_call_logs")).toBe(true));
		expect(await screen.findByText("Yuna wrote about the bookstore.")).toBeInTheDocument();
		expect(screen.getByText("서점 앞에 섰다.")).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("button", { name: /중지|멈추기|정지/ }));
		await waitFor(() => expect(mock!.calls.find((c) => c.cmd === "cancel")?.args).toEqual({ requestId: "running-1" }));
	});

	it("log keeps error toasts and shows the backend app log", async () => {
		mock = installInvokeMock((cmd) => {
			if (cmd === "get_app_log_tail") return [{ time: Date.now(), level: "warn", source: "cache", message: "Could not save AI call summary" }];
			return null;
		});

		toasts.error("연결 실패");
		render(LogSection);

		expect(await screen.findByText("연결 실패")).toBeInTheDocument();
		expect(await screen.findByText("Could not save AI call summary")).toBeInTheDocument();
	});
});
