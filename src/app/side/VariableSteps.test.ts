import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { createSubscriber } from "svelte/reactivity";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
	StoryRecordV1_Serialize as Story,
	StoryVariablesV1_Serialize as Variables,
	VariableStepV1_Serialize as Step,
} from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import Status from "./Status.svelte";
import StatusButton from "../StatusButton.svelte";
import VariableSteps from "./VariableSteps.svelte";

function createSignal<T>(initial: T) {
	let value = initial;
	const listeners = new Set<() => void>();
	const subscribe = createSubscriber(update => {
		listeners.add(update);
		return () => listeners.delete(update);
	});
	return {
		get value() {
			subscribe();
			return value;
		},
		set value(next: T) {
			value = next;
			for (const update of listeners) update();
		},
	};
}

const { epochSignal, changesSignal, mockApp } = vi.hoisted(() => {
	const epochSignal = { current: null as ReturnType<typeof createSignal<number>> | null };
	const changesSignal = { current: null as ReturnType<typeof createSignal<number>> | null };
	const mockApp = {
		settings: { externalMedia: true, theme: "sky" },
		get personaEpoch() {
			return epochSignal.current ? epochSignal.current.value : 0;
		},
		get changes() {
			return changesSignal.current ? changesSignal.current.value : 0;
		},
		fence: () => ({ expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" }),
		touch: vi.fn(),
		show: vi.fn(),
		commands: {
			storyVariablesV1: vi.fn<(storyId: string, atSeq: string | null, channel: string | null) => Promise<Variables>>(),
			storyVariableHistoryV1: vi.fn<(storyId: string, channel: string | null) => Promise<Step[]>>(),
			storyVariablesSetV1: vi.fn(),
			htmlViewV1: vi.fn(async (_html: string) => "https://sandbox.local/view"),
		},
	};
	return { epochSignal, changesSignal, mockApp };
});

vi.mock("$/app/state.svelte", () => ({
	useApp: () => mockApp,
}));

function makeStory(id = "story-1"): Story {
	return {
		id,
		title: "등대의 밤",
		parentId: null,
		forkSeq: null,
		personaId: "me",
		clock: { effectiveClockAtMs: "1700000000000", driver: "narrative" },
		metaJson: "{}",
		createdAtMs: "1700000000000",
		updatedAtMs: "1700000000000",
		cacheEpoch: "0",
		visibilityEpoch: "1",
		restoreGeneration: "1",
	} as unknown as Story;
}

function step(partial: Partial<Step> & Pick<Step, "seq" | "key" | "toJson">): Step {
	return {
		ordinal: 0,
		source: "message",
		actorName: "유나",
		excerpt: "등대 불빛이 켜졌다.",
		atMs: "1700000000000",
		fromJson: null,
		...partial,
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
	epochSignal.current = createSignal(0);
	changesSignal.current = createSignal(0);
	mockApp.settings = { externalMedia: true, theme: "sky" };
	mockApp.show.mockReset();
	mockApp.touch.mockReset();
	mockApp.commands.storyVariablesV1.mockReset();
	mockApp.commands.storyVariableHistoryV1.mockReset();
	mockApp.commands.storyVariablesSetV1.mockReset();
	mockApp.commands.htmlViewV1.mockClear();
});

afterEach(() => {
	cleanup();
});

describe("VariableSteps", () => {
	it("BigInt(seq) 내림차순 턴 그룹화, ordinal 오름차순 정렬, 평문 발췌문, 출처 배지, 엄격한 숫자 증감을 표시한다", async () => {
		const history: Step[] = [
			step({ seq: "9007199254740993", ordinal: 0, key: "hp", fromJson: "100", toJson: "90", source: "message", actorName: "유나", excerpt: "이전 장면" }),
			// Deliberately scrambled ordinal order inside newer > MAX_SAFE_INTEGER seq
			step({ seq: "9007199254740995", ordinal: 1, key: "flag", fromJson: "false", toJson: "true", source: "regex_bridge", actorName: "유나", excerpt: "<b>안전</b> 문맥" }),
			step({ seq: "9007199254740995", ordinal: 0, key: "hp", fromJson: "90", toJson: "105", source: "message", actorName: "유나", excerpt: "<b>안전</b> 문맥" }),
			step({ seq: "9007199254740995", ordinal: 2, key: "code", fromJson: '"10"', toJson: '"25"', source: "script", actorName: "유나", excerpt: "<b>안전</b> 문맥" }),
		];
		mockApp.commands.storyVariableHistoryV1.mockResolvedValue(history);

		const { container } = render(VariableSteps, { story: makeStory() });
		const list = await screen.findByRole("list", { name: t("status.tabHistory") });
		const items = within(list).getAllByRole("listitem");
		expect(items).toHaveLength(2);

		// First turn card must be seq 9007199254740995 (BigInt descending)
		const newer = items[0];
		expect(newer).toHaveTextContent("<b>안전</b> 문맥");
		// Plain text binding, NEVER {@html}
		expect(newer.querySelector("b")).toBeNull();

		// Inside newer turn, ordinal 0 (hp) → ordinal 1 (flag) → ordinal 2 (code)
		const changeRows = [...newer.querySelectorAll(".change")];
		expect(changeRows.map(r => r.querySelector(".key")?.textContent)).toEqual(["hp", "flag", "code"]);

		// Numeric JSON delta only on real numbers
		expect(changeRows[0]).toHaveTextContent("90 → 105 (+15)");
		expect(changeRows[1]).toHaveTextContent("false → true");
		expect(changeRows[1]).not.toHaveTextContent("(+1)");
		expect(changeRows[2]).toHaveTextContent("10 → 25");
		expect(changeRows[2]).not.toHaveTextContent("(+15)");

		// Source badges
		expect(within(changeRows[0] as HTMLElement).getByText(t("status.source.message"))).toBeInTheDocument();
		expect(within(changeRows[1] as HTMLElement).getByText(t("status.source.regex_bridge"))).toBeInTheDocument();
		expect(within(changeRows[2] as HTMLElement).getByText(t("status.source.script"))).toBeInTheDocument();

		// Older turn shows negative delta
		expect(items[1]).toHaveTextContent("100 → 90 (-10)");
		expect(items[1]).toHaveTextContent("이전 장면");

		// Key filter chips appear when >= 2 keys
		const filterGroup = screen.getByRole("radiogroup", { name: t("status.values") });
		await fireEvent.click(within(filterGroup).getByLabelText("flag"));
		expect(within(list).getAllByRole("listitem")).toHaveLength(1);
		expect(container.textContent).not.toContain("이전 장면");
	});

	it("메시지·브리지·발췌문 있는 스크립트 턴만 이동 버튼으로 렌더링하고 수동·원문 없는 스크립트는 이동하지 않는다", async () => {
		const story = makeStory();
		const history: Step[] = [
			step({ seq: "10", key: "hp", fromJson: "10", toJson: "20", source: "message", excerpt: "공격" }),
			step({ seq: "11", key: "hp", fromJson: "20", toJson: "30", source: "manual", actorName: null, excerpt: null }),
			step({ seq: "12", key: "hp", fromJson: "30", toJson: "40", source: "script", actorName: null, excerpt: null }),
			step({ seq: "13", key: "hp", fromJson: "40", toJson: "50", source: "script", actorName: "유나", excerpt: "스크립트 문맥" }),
			step({ seq: "14", key: "hp", fromJson: "50", toJson: "60", source: "regex_bridge", actorName: "유나", excerpt: null }),
		];
		mockApp.commands.storyVariableHistoryV1.mockResolvedValue(history);

		render(VariableSteps, { story });
		const list = await screen.findByRole("list", { name: t("status.tabHistory") });
		const items = within(list).getAllByRole("listitem");
		// Descending order: 14 (regex_bridge), 13 (script+excerpt), 12 (script no excerpt), 11 (manual), 10 (message)
		expect(items).toHaveLength(5);

		// Jumpable: 14, 13, 10
		const btn14 = within(items[0]).getByRole("button");
		const btn13 = within(items[1]).getByRole("button");
		const btn10 = within(items[4]).getByRole("button");

		// Non-jumpable: 12 (standalone script), 11 (manual)
		expect(within(items[2]).queryByRole("button")).toBeNull();
		expect(within(items[3]).queryByRole("button")).toBeNull();
		expect(within(items[3]).getByText(t("status.source.manual"))).toBeInTheDocument();

		await fireEvent.click(btn14);
		await fireEvent.click(btn13);
		await fireEvent.click(btn10);
		expect(mockApp.show).toHaveBeenNthCalledWith(1, "story-1", "14");
		expect(mockApp.show).toHaveBeenNthCalledWith(2, "story-1", "13");
		expect(mockApp.show).toHaveBeenNthCalledWith(3, "story-1", "10");
	});

	it("personaEpoch 변경 시 이전 이력을 즉시 비우고 지연된 이전 응답을 폐기한다", async () => {
		const epoch0Initial = deferred<Step[]>();
		const epoch1Next = deferred<Step[]>();
		mockApp.commands.storyVariableHistoryV1
			.mockReturnValueOnce(epoch0Initial.promise)
			.mockReturnValueOnce(epoch1Next.promise);

		render(VariableSteps, { story: makeStory() });
		expect(mockApp.commands.storyVariableHistoryV1).toHaveBeenCalledTimes(1);

		// Bump personaEpoch while epoch 0 request is still in-flight
		epochSignal.current!.value = 1;
		await waitFor(() => expect(mockApp.commands.storyVariableHistoryV1).toHaveBeenCalledTimes(2));

		// Late epoch 0 response resolves → must be discarded
		epoch0Initial.resolve([step({ seq: "1", key: "secret", fromJson: null, toJson: '"LEAK"', excerpt: "비밀" })]);
		await Promise.resolve();
		expect(screen.queryByText("LEAK")).toBeNull();

		// Epoch 1 resolves → rendered
		epoch1Next.resolve([step({ seq: "2", key: "hp", fromJson: null, toJson: "88", excerpt: "새 페르소나" })]);
		expect(await screen.findByText("새 페르소나")).toBeInTheDocument();

		// Bump personaEpoch again with pending request → previous list immediately cleared
		const epoch2Pending = deferred<Step[]>();
		mockApp.commands.storyVariableHistoryV1.mockReturnValueOnce(epoch2Pending.promise);
		epochSignal.current!.value = 2;
		await waitFor(() => expect(screen.queryByText("새 페르소나")).toBeNull());
	});

	it("limit 초과 시 더 보기 버튼으로 나머지 턴을 펼친다", async () => {
		const history = [
			step({ seq: "1", key: "hp", toJson: "10", excerpt: "첫 턴" }),
			step({ seq: "2", key: "hp", toJson: "20", excerpt: "둘째 턴" }),
			step({ seq: "3", key: "hp", toJson: "30", excerpt: "셋째 턴" }),
		];
		mockApp.commands.storyVariableHistoryV1.mockResolvedValue(history);

		render(VariableSteps, { story: makeStory(), limit: 2 });
		const list = await screen.findByRole("list", { name: t("status.tabHistory") });
		expect(within(list).getAllByRole("listitem")).toHaveLength(2);

		const moreBtn = screen.getByRole("button", { name: t("status.showMoreHistory", { count: "1" }) });
		await fireEvent.click(moreBtn);
		expect(within(list).getAllByRole("listitem")).toHaveLength(3);
	});

	it("steps prop이 전달되면 추가 IPC 없이 name 필터와 단일 변수 버튼 구조를 적용한다", async () => {
		const provided = [
			step({ seq: "1", ordinal: 0, key: "hp", fromJson: null, toJson: "30", source: "manual", actorName: null, excerpt: null }),
			step({ seq: "1", ordinal: 1, key: "hp", fromJson: "30", toJson: "45", source: "message", actorName: "유나", excerpt: "체력 변화" }),
			step({ seq: "2", ordinal: 0, key: "mp", fromJson: "10", toJson: "20", excerpt: "마력 변화" }),
		];

		render(VariableSteps, { story: makeStory(), name: "hp", steps: provided });
		const list = await screen.findByRole("list", { name: t("status.history", { name: "hp" }) });
		const buttons = within(list).getAllByRole("button");
		expect(buttons.map(b => b.querySelector("span")?.textContent)).toEqual(["30 → 45 (+15)", "– → 30"]);
		expect(list).toHaveTextContent("체력 변화");
		expect(list).toHaveTextContent(t("status.source.manual"));
		expect(list).not.toHaveTextContent("마력 변화");
		expect(mockApp.commands.storyVariableHistoryV1).not.toHaveBeenCalled();

		await fireEvent.click(buttons[0]);
		expect(mockApp.show).toHaveBeenCalledWith("story-1", "1");
	});
});

describe("Status", () => {
	const sampleVars: Variables = {
		panels: [{ itemId: "p1", name: "기본 상태창", html: '<p>HP 80</p><img src="https://evil.test/x.png">' }],
		variables: [{ key: "hp", valueJson: "80", description: "", kind: "number", min: 0, max: 100 }],
	} as unknown as Variables;

	it("opens only the current status from the floating or top status button", async () => {
		mockApp.commands.storyVariablesV1.mockResolvedValue(sampleVars);
		render(StatusButton, { story: makeStory() });
		await fireEvent.click(screen.getByRole("button", { name: t("status.show") }));
		const popup = await screen.findByRole("dialog", { name: t("status.show") });
		await waitFor(() => expect(popup.querySelector("iframe")).not.toBeNull());
		expect(popup.querySelector("iframe")?.getAttribute("srcdoc")).toContain("HP 80");
		expect(within(popup).queryByRole("radiogroup")).toBeNull();
		expect(within(popup).queryByRole("textbox")).toBeNull();
		expect(within(popup).queryByRole("button", { name: t("status.add") })).toBeNull();
		expect(mockApp.commands.storyVariableHistoryV1).not.toHaveBeenCalled();
	});

	it("인라인 모드에서는 히스토리가 기본 접힘 상태(IPC 0회)이고 토글 시에만 로드한다", async () => {
		mockApp.commands.storyVariablesV1.mockResolvedValue(sampleVars);
		mockApp.commands.storyVariableHistoryV1.mockResolvedValue([
			step({ seq: "5", key: "hp", fromJson: "70", toJson: "80", excerpt: "회복했다" }),
		]);

		const { container } = render(Status, { story: makeStory(), inline: true });
		const toggle = await screen.findByRole("button", { name: t("status.showHistory") });
		expect(toggle).toHaveAttribute("aria-expanded", "false");
		expect(mockApp.commands.storyVariableHistoryV1).not.toHaveBeenCalled();

		// Status panel frame uses strict status-panel isolation
		const iframe = container.querySelector("iframe");
		expect(iframe?.getAttribute("sandbox")).toBe("allow-same-origin");
		expect(iframe?.getAttribute("srcdoc")).not.toContain("https://evil.test");
		expect(mockApp.commands.htmlViewV1).not.toHaveBeenCalled();

		// Expand inline history → loads once
		await fireEvent.click(toggle);
		expect(await screen.findByText("회복했다")).toBeInTheDocument();
		expect(mockApp.commands.storyVariableHistoryV1).toHaveBeenCalledTimes(1);
		expect(screen.getByRole("button", { name: t("status.hideHistory") })).toHaveAttribute("aria-expanded", "true");
	});

	it("사이드바 모드에서 현재 상태 / 변화 기록 탭을 전환할 수 있다", async () => {
		mockApp.commands.storyVariablesV1.mockResolvedValue(sampleVars);
		mockApp.commands.storyVariableHistoryV1.mockResolvedValue([
			step({ seq: "9", key: "hp", fromJson: "60", toJson: "80", excerpt: "사이드바 기록" }),
		]);

		render(Status, { story: makeStory(), inline: false });
		const switcher = await screen.findByRole("radiogroup", { name: t("side.status") });
		expect(within(switcher).getByLabelText(t("status.tabNow"))).toBeChecked();
		expect(mockApp.commands.storyVariableHistoryV1).not.toHaveBeenCalled();

		await fireEvent.click(within(switcher).getByLabelText(t("status.tabHistory")));
		expect(await screen.findByText("사이드바 기록")).toBeInTheDocument();
		expect(mockApp.commands.storyVariableHistoryV1).toHaveBeenCalledTimes(1);
	});
});
