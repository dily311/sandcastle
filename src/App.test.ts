import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
	invoke: vi.fn(async (cmd: string) => {
		if (cmd === "health_v1") {
			return {
				lifecycleState: { phase: "ready" },
				pid: 1234,
				appVersion: "3.0.0-alpha.0",
				buildProfile: "debug",
				sessionId: "sess-1",
				previousSessionUnclean: false,
				webviewVersion: "130.0.0.0",
				webviewProcessFailures: 0,
				frontendMountCount: 1,
				lastHeartbeatMs: "1000",
			};
		}
		if (cmd === "diag_tail_v1") {
			return { entries: [], logPath: null, panicCount: 0 };
		}
		return null;
	}),
}));

import App from "./App.svelte";

describe("Phase 0 Shell App", () => {
	it("renders header and connects to health_v1", async () => {
		render(App);
		expect(screen.getByText("Sandcastle v3 — Phase 0 Instrumented Shell")).toBeInTheDocument();
		expect(await screen.findByText(/sess-1/)).toBeInTheDocument();
	});
});
