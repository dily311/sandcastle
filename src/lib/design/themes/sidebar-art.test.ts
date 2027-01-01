import { readFileSync } from "node:fs";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import App from "$/app/App.svelte";
import { limits } from "$/app/layout.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../../../vitest.setup";

const dimensions = (file: string) => {
	const bytes = readFileSync(file);
	expect(bytes.toString("ascii", 0, 4)).toBe("RIFF");
	expect(bytes.toString("ascii", 8, 16)).toBe("WEBPVP8L");
	expect(bytes[20]).toBe(0x2f);
	const bits = bytes.readUInt32LE(21);
	return { width: (bits & 0x3fff) + 1, height: ((bits >>> 14) & 0x3fff) + 1 };
};

describe("sidebar art", () => {
	beforeEach(() => {
		history.replaceState(null, "", "#/");
		localStorage.clear();
		setNarrow(false);
	});
	afterEach(() => cleanup());

	it.each([
		["dither-cloud", 960],
		["pixel-dusk", 960],
		["pixel-dungeon", 264],
	] as const)("uses full-width, bottom-left anchored artwork for %s", (theme, height) => {
		const folder = "src/lib/design/themes/" + theme;
		const image = dimensions(folder + "/nav.webp");
		expect(image).toEqual({ width: 540, height });
		expect(image.width).toBeGreaterThanOrEqual(limits.left.max * 1.25);
		const css = readFileSync(folder + "/theme.css", "utf8");
		const art = css.match(/\[data-art='nav'\] > :nth-child\(1\) \{([^}]+)\}/)?.[1];
		expect(art).toBeDefined();
		expect(art).toContain("inset: auto 0 0");
		expect(art).toContain("height: " + height + "px");
		if (theme === "dither-cloud") {
			expect(art).toContain("background-image: url('./nav.webp')");
			expect(art).toContain("background-position: 0 100%");
			expect(art).not.toContain("background-size:");
		} else {
			expect(art).toContain("background: url('./nav.webp') 0 100% / 540px " + height + "px no-repeat");
		}
	});

	it("keeps the theme artwork slot mounted while resizing the actual left sidebar", async () => {
		const transport = createMockTransport();
		await transport.commands.appSettingsSetV1({ theme: "pixel-dusk" });
		render(App, { transport });
		const sidebar = await screen.findByRole("complementary", { name: "메뉴" }, { timeout: 15000 });
		await waitFor(() => expect(document.documentElement).toHaveAttribute("data-theme", "pixel-dusk"));
		const art = sidebar.querySelector("[data-art='nav']");
		expect(art).not.toBeNull();
		const grip = screen.getByRole("separator", { name: "왼쪽 사이드바 너비" });
		expect(grip).toHaveAttribute("aria-valuenow", String(limits.left.normal));
		for (let i = 0; i < 20; i++) await fireEvent.keyDown(grip, { key: "ArrowRight" });
		expect(grip).toHaveAttribute("aria-valuenow", String(limits.left.max));
		expect(sidebar.parentElement?.style.width).toBe(limits.left.max / 16 + "rem");
		expect(sidebar.querySelector("[data-art='nav']")).toBe(art);
		await fireEvent.dblClick(grip);
		expect(grip).toHaveAttribute("aria-valuenow", String(limits.left.normal));
		expect(sidebar.querySelector("[data-art='nav']")).toBe(art);
	}, 30000);

	it("continues to show the artwork in the narrow drawer without a desktop width override", async () => {
		setNarrow(true);
		const transport = createMockTransport();
		await transport.commands.appSettingsSetV1({ theme: "pixel-dungeon" });
		render(App, { transport });
		await fireEvent.click(await screen.findByRole("button", { name: "왼쪽 사이드바 열기" }, { timeout: 15000 }));
		const sidebar = await screen.findByRole("complementary", { name: "메뉴" });
		expect(sidebar.querySelector("[data-art='nav']")).not.toBeNull();
		expect(sidebar.parentElement).toHaveClass("drawer");
		expect(sidebar.parentElement?.style.width).toBe("");
		expect(screen.queryByRole("separator", { name: "왼쪽 사이드바 너비" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "왼쪽 사이드바 닫기" }));
		await waitFor(() => expect(screen.queryByRole("complementary", { name: "메뉴" })).toBeNull());
	}, 30000);
});
