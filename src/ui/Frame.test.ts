import { cleanup, render } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import Frame from "./Frame.svelte";

const { mockApp } = vi.hoisted(() => ({
	mockApp: {
		settings: { externalMedia: false, theme: "sky" },
		commands: {
			htmlViewV1: vi.fn(async (_html: string) => "https://sandbox.local/view"),
		},
	},
}));

vi.mock("$/app/state.svelte", () => ({
	useApp: () => mockApp,
}));

const THEME_TOKENS: Record<string, string> = {
	"--color-text": "#27272a",
	"--text-story": "400 16px / 30px serif",
	"--space-8": "8px",
	"--space-12": "12px",
	"--radius-control": "8px",
	"--color-selected": "#e4e4e7",
	"--text-body": "400 14px / 20px sans-serif",
	"--height-meter": "6px",
	"--radius-round": "999px",
	"--color-line": "#e4e4e7",
	"--color-accent": "#04a5e5",
	"--color-red-fill": "#d20f39",
	"--color-orange-fill": "#fe640b",
	"--color-yellow-fill": "#e6ae1f",
	"--color-green-fill": "#43a32e",
	"--color-teal-fill": "#2a9da4",
	"--color-blue-fill": "#1e66f5",
	"--color-purple-fill": "#8839ef",
	"--color-pink-fill": "#ea76cb",
};

beforeEach(() => {
	vi.useFakeTimers();
	mockApp.settings = { externalMedia: false, theme: "sky" };
	mockApp.commands.htmlViewV1.mockClear();
	for (const [name, value] of Object.entries(THEME_TOKENS)) {
		document.documentElement.style.setProperty(name, value);
	}
});

afterEach(() => {
	cleanup();
	vi.useRealTimers();
	for (const name of Object.keys(THEME_TOKENS)) {
		document.documentElement.style.removeProperty(name);
	}
});

describe("Frame", () => {
	it("status-panel 모드에서는 externalMedia 설정을 무시하고 htmlViewV1 없이 엄격한 srcdoc만 렌더링한다", async () => {
		mockApp.settings.externalMedia = true;
		const html =
			'<p>HP 80</p>'
			+ '<img src="https://a.test/leak.png" alt="leak">'
			+ '<img src="data:image/png;base64,AA" alt="ok">'
			+ '<div style="background:url(https://b.test/bg.png)">bg</div>'
			+ '<style>.x{background:url(https://c.test/css.png)}</style>'
			+ '<a href="https://d.test/out">외부</a>'
			+ '<a href="#top">내부</a>'
			+ '<span class="sc-gauge" data-tone="pink"><span class="sc-gauge-track"><span class="sc-gauge-fill" style="width:65%"></span></span></span>';

		const { container } = render(Frame, { html, title: "상태창", mode: "status-panel" });
		await vi.advanceTimersByTimeAsync(1000);

		expect(mockApp.commands.htmlViewV1).not.toHaveBeenCalled();
		const iframe = container.querySelector("iframe");
		expect(iframe).not.toBeNull();
		expect(iframe?.getAttribute("sandbox")).toBe("allow-same-origin");
		expect(iframe?.getAttribute("src")).toBeNull();

		const srcdoc = iframe?.getAttribute("srcdoc") ?? "";
		expect(srcdoc).toContain("default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:");
		expect(srcdoc).not.toMatch(/https:\/\//i);
		expect(srcdoc).not.toContain('data-external=""');
		expect(srcdoc).not.toContain("<button");
		expect(srcdoc).toContain('src="data:image/png;base64,AA"');
		expect(srcdoc).toContain('href="#top"');

		// .sc-gauge 테마 토큰 스타일 주입 확인
		expect(srcdoc).toContain(".sc-gauge{");
		expect(srcdoc).toContain(".sc-gauge-track{");
		expect(srcdoc).toContain(".sc-gauge-fill{");
		expect(srcdoc).toContain("height:6px");
		expect(srcdoc).toContain("border-radius:999px");
		expect(srcdoc).toContain("background:#e4e4e7");
		for (const [tone, token] of [
			["accent", "--color-accent"],
			["red", "--color-red-fill"],
			["orange", "--color-orange-fill"],
			["yellow", "--color-yellow-fill"],
			["green", "--color-green-fill"],
			["teal", "--color-teal-fill"],
			["blue", "--color-blue-fill"],
			["purple", "--color-purple-fill"],
			["pink", "--color-pink-fill"],
		] as const) {
			expect(srcdoc).toContain(`.sc-gauge[data-tone="${tone}"]{--sc-gauge-fill:${THEME_TOKENS[token]}}`);
		}

		// forged data-external 클릭도 status-panel 모드에서는 외부 로드를 트리거하지 않음
		const fakeDoc = document.implementation.createHTMLDocument("panel");
		const fakeButton = fakeDoc.createElement("button");
		fakeButton.setAttribute("data-external", "");
		fakeDoc.body.append(fakeButton);
		Object.defineProperty(iframe, "contentDocument", { value: fakeDoc, configurable: true });
		iframe?.dispatchEvent(new Event("load"));
		fakeButton.click();
		await vi.advanceTimersByTimeAsync(1000);
		expect(mockApp.commands.htmlViewV1).not.toHaveBeenCalled();
	});

	it("기본 content 모드에서는 기존 외부 미디어 차단/허용 동작을 유지한다", async () => {
		const html = '<img src="https://a.test/1.png" alt="등대">';

		// externalMedia = false: data-external 버튼이 있는 srcdoc 유지, htmlViewV1 미호출
		const first = render(Frame, { html, title: "본문" });
		await vi.advanceTimersByTimeAsync(1000);
		expect(mockApp.commands.htmlViewV1).not.toHaveBeenCalled();
		const blockedFrame = first.container.querySelector("iframe");
		expect(blockedFrame?.getAttribute("sandbox")).toBe("allow-same-origin");
		expect(blockedFrame?.getAttribute("srcdoc")).toContain('data-external=""');
		first.unmount();

		// externalMedia = true: WAIT 이후 htmlViewV1 호출 및 allow-scripts iframe 전환
		mockApp.settings.externalMedia = true;
		const second = render(Frame, { html, title: "본문" });
		await vi.advanceTimersByTimeAsync(350);
		expect(mockApp.commands.htmlViewV1).toHaveBeenCalledTimes(1);
		const allowedFrame = second.container.querySelector("iframe");
		expect(allowedFrame?.getAttribute("sandbox")).toBe("allow-scripts");
		expect(allowedFrame?.getAttribute("src")).toBe("https://sandbox.local/view");
	});
});
