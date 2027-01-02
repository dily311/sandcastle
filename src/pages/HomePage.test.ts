import { cleanup, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "$/app/App.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";

beforeEach(() => {
	localStorage.clear();
	history.replaceState(null, "", "#/");
});
afterEach(() => cleanup());

const home = async () => {
	await screen.findByRole("navigation", { name: "화면" });
	return within(screen.getByRole("main"));
};

describe("홈 화면", () => {
	it("대화가 없으면 첫 대화를 만들라고 한다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "storyListV1").mockResolvedValue([]);
		render(App, { transport });
		const main = await home();
		expect(await main.findByRole("heading", { name: "아직 대화가 없습니다." })).toBeInTheDocument();
		expect(main.queryByRole("region", { name: "이어 읽기" })).toBeNull();
		expect(main.queryByRole("region", { name: "대화" })).toBeNull();
	});

	it("대화가 하나면 이어 읽기만 보이고, 같은 대화를 아래에 또 두지 않는다", async () => {
		const transport = createMockTransport();
		const all = await transport.commands.storyListV1(false);
		vi.spyOn(transport.commands, "storyListV1").mockResolvedValue(all.filter(s => s.id === "story-root"));
		render(App, { transport });
		const main = await home();
		const last = within(await main.findByRole("region", { name: "이어 읽기" }));
		const go = last.getByRole("link", { name: "Bookstore Saturday 이어 가기" });
		expect(go).toHaveAttribute("href", "#/story/story-root");
		expect(go.querySelector<HTMLElement>(".icon")?.style.getPropertyValue("--shape")).toBe("var(--icon-next)");
		expect(last.getByRole("button", { name: "Bookstore Saturday 메뉴" })).toBeInTheDocument();
		expect(main.queryByRole("region", { name: "대화" })).toBeNull();
	});

	it("대화가 여럿이면 아래에 대화 목록도 보인다", async () => {
		const transport = createMockTransport();
		await transport.commands.storyCreateV1({ title: "막차가 떠난 뒤", personaId: "person-me", clockDriver: "manual", initialClockAtMs: "0", metaJson: "{}" });
		render(App, { transport });
		const main = await home();
		await main.findByRole("region", { name: "이어 읽기" });
		const grid = within(await main.findByRole("region", { name: "대화" }));
		expect(grid.getByRole("link", { name: "막차가 떠난 뒤" })).toBeInTheDocument();
		expect(grid.getByRole("link", { name: "Bookstore Saturday" })).toBeInTheDocument();
	});
});
