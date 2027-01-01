import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import { saveFile } from "../files";
import OriginalImport from "./OriginalImport.svelte";
vi.mock("../files", () => ({ saveFile: vi.fn(async () => {}) }));
afterEach(cleanup);
it("downloads the untouched original as JSON data only after clicking", async () => {
	const raw = JSON.stringify([{ findRegex: "hello", replaceString: "x".repeat(4097) }]);
	render(OriginalImport, { raw, name: "Example" });
	expect(saveFile).not.toHaveBeenCalled();
	await fireEvent.click(screen.getByRole("button", { name: t("tavern.originalJson", { name: "Example" }) }));
	expect(saveFile).toHaveBeenCalledTimes(1);
	const [name, blob] = vi.mocked(saveFile).mock.calls[0];
	expect(name).toBe("original-import.json");
	expect(blob.type).toBe("application/json");
	const contents = await new Promise<string>((resolve, reject) => { const reader = new FileReader(); reader.onload = () => resolve(String(reader.result)); reader.onerror = reject; reader.readAsText(blob); });
	expect(contents).toBe(raw);
});
