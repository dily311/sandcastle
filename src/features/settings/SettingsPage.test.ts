import { fireEvent, render, screen } from "@testing-library/svelte";
import { get } from "svelte/store";
import { beforeEach, describe, expect, it } from "vitest";
import SettingsPage from "./SettingsPage.svelte";
import { settingsStore } from "./settingsStore";

describe("SettingsPage", () => {
	beforeEach(() => {
		settingsStore.reset();
	});

	it("renders providers, budget, and plugins sections with expected defaults", () => {
		render(SettingsPage);

		expect(screen.getByRole("heading", { name: "공급자" })).toBeInTheDocument();
		expect(screen.getByText("연결 없음")).toBeInTheDocument();

		expect(screen.getByRole("heading", { name: "예산" })).toBeInTheDocument();
		expect(screen.getByLabelText("일일 한도 (USD)")).toHaveValue(null);
		expect(screen.getByLabelText("월간 한도 (USD)")).toHaveValue(null);

		expect(screen.getByRole("heading", { name: "플러그인" })).toBeInTheDocument();
		expect(
			screen.getByText(/유료 호출이 있는 플러그인을 켜면 그 안의 자동 호출까지 동의한 것으로 봅니다/),
		).toBeInTheDocument();

		for (const name of ["폰", "메모리", "스케줄"]) {
			const toggle = screen.getByRole("switch", { name });
			expect(toggle).toHaveAttribute("aria-checked", "false");
		}
	});

	it("updates the stub store when toggling a core plugin", async () => {
		render(SettingsPage);

		const memorySwitch = screen.getByRole("switch", { name: "메모리" });
		expect(get(settingsStore.state).plugins.find((p) => p.id === "memory")?.enabled).toBe(false);

		await fireEvent.click(memorySwitch);
		expect(memorySwitch).toHaveAttribute("aria-checked", "true");
		expect(get(settingsStore.state).plugins.find((p) => p.id === "memory")?.enabled).toBe(true);

		await fireEvent.click(memorySwitch);
		expect(memorySwitch).toHaveAttribute("aria-checked", "false");
		expect(get(settingsStore.state).plugins.find((p) => p.id === "memory")?.enabled).toBe(false);
	});

	it("updates budget limits in the stub store", async () => {
		render(SettingsPage);

		const daily = screen.getByLabelText("일일 한도 (USD)");
		const monthly = screen.getByLabelText("월간 한도 (USD)");

		await fireEvent.change(daily, { target: { value: "5" } });
		await fireEvent.change(monthly, { target: { value: "50" } });

		expect(get(settingsStore.state).budget).toEqual({ dailyUsd: 5, monthlyUsd: 50 });
	});
});
