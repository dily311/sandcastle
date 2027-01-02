import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { moment } from "$/ui/time";
import App from "./App.svelte";

afterEach(cleanup);
it("날짜 형식을 미리 보고 적용하며 잘못된 형식을 저장하지 않는다", async () => {
	localStorage.clear();
	history.replaceState(null, "", "#/settings/general");
	const transport = createMockTransport();
	render(App, { transport });
	const input = await screen.findByRole("textbox", { name: "날짜 형식" });
	const apply = screen.getByRole("button", { name: "적용" });
	expect(apply).toBeDisabled();
	await fireEvent.input(input, { target: { value: "yyyy-MM-QQ" } });
	expect(apply).toBeDisabled();
	expect(await screen.findByText(/유효한 Luxon 날짜 형식을 입력하세요/)).toBeInTheDocument();
	await fireEvent.input(input, { target: { value: "yyyy-MM-dd" } });
	expect(await screen.findByText(/미리보기: \d{4}-\d{2}-\d{2}/)).toBeInTheDocument();
	await fireEvent.click(apply);
	await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).dateFormat).toBe("yyyy-MM-dd"));
	const at = new Date(2025, 0, 2, 8, 5).getTime();
	expect(moment(at, "ko")).toMatch(/^2025-01-02 /);
	await fireEvent.input(input, { target: { value: "yyyy년 M월 d일 (ccc)" } });
	expect(await screen.findByText(/미리보기: \d{4}년 \d{1,2}월 \d{1,2}일 \(.+\)/)).toBeInTheDocument();
	await fireEvent.input(input, { target: { value: "" } });
	await fireEvent.click(apply);
	await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).dateFormat).toBe(""));
	expect(moment(at, "ko")).toBe(new Date(at).toLocaleString("ko", { dateStyle: "medium", timeStyle: "short" }));
});
it("저장된 날짜 형식은 이야기의 실제 장면 날짜에도 표시된다", async () => {
	localStorage.clear();
	history.replaceState(null, "", "#/story/story-root");
	const transport = createMockTransport();
	await transport.commands.appSettingsSetV1({ dateFormat: "yyyy년 M월 d일" });
	render(App, { transport });
	await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" });
	await waitFor(() => {
		const when = document.querySelector('[data-part="chapter-when"]');
		expect(when).toHaveTextContent(/\d{4}년 \d{1,2}월 \d{1,2}일/);
	});
});