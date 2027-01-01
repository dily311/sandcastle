import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import Toasts from "./Toasts.svelte";
import { showError, showInfo, toasts } from "./notices.svelte";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.clearAllTimers();
	vi.useRealTimers();
});

it("automatically expires info and error notices independently", async () => {
	const { container } = render(Toasts, { place: "top_right" });
	showInfo("Info");
	showError("Failure", "SAVE_FAILED");
	await tick();
	expect(container.querySelector('[data-place="top_right"]')).not.toBeNull();
	expect(screen.getByRole("status")).toHaveTextContent("Info");
	expect(screen.getByRole("alert")).toHaveTextContent("Failure");
	await vi.advanceTimersByTimeAsync(4999);
	expect(screen.getByRole("status")).toBeInTheDocument();
	await vi.advanceTimersByTimeAsync(1);
	expect(screen.queryByRole("status")).toBeNull();
	expect(screen.getByRole("alert")).toBeInTheDocument();
	await vi.advanceTimersByTimeAsync(3000);
	expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps manual close and does not let an older timeout dismiss a newer notice", async () => {
	render(Toasts);
	showError("Failure", "SAVE_FAILED");
	showError("Failure", "SAVE_FAILED");
	await tick();
	expect(screen.getAllByRole("alert")).toHaveLength(1);
	await fireEvent.click(screen.getByRole("button", { name: t("common.dismiss") }));
	expect(screen.queryByRole("alert")).toBeNull();
	await vi.advanceTimersByTimeAsync(4000);
	showError("Failure", "SAVE_FAILED");
	await tick();
	await vi.advanceTimersByTimeAsync(4000);
	expect(screen.getByRole("alert")).toBeInTheDocument();
	await vi.advanceTimersByTimeAsync(4000);
	expect(screen.queryByRole("alert")).toBeNull();
});
