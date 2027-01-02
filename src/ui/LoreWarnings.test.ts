import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import LoreWarnings from "./LoreWarnings.svelte";

afterEach(cleanup);

it("미리보기와 직전 요청에서 판정하지 못한 월드인포를 따로 표시한다", () => {
	render(LoreWarnings, {
		preview: {
			loreReport: { skipped: 3, examples: [
				{ book: "항구", entry: "안개", reason: "invalid" },
				{ book: "항구", entry: "배", reason: "limit" },
			] },
			lastLoreReport: { skipped: 1, examples: [{ book: "숲", entry: "비", reason: "budget" }] },
		},
	});
	expect(screen.getByText(/미리보기에서 월드인포 3개/)).toBeInTheDocument();
	expect(screen.getByText(/직전 요청에서 월드인포 1개/)).toBeInTheDocument();
	expect(screen.getByText(/항구 · 안개 — 정규식 문법/)).toBeInTheDocument();
	expect(screen.getByText(/항구 · 배 — 패턴 길이/)).toBeInTheDocument();
	expect(screen.getByText("숲 · 비 — 검사 시간 초과")).toBeInTheDocument();
	expect(screen.getByText("그 외 1개")).toBeInTheDocument();
});

it("누락이 없거나 이전 버전에서 진단이 빠져 있으면 경고하지 않는다", () => {
	const { container } = render(LoreWarnings, { preview: { loreReport: { skipped: 0, examples: [] } } });
	expect(container.querySelector("details")).toBeNull();
});
