import { it, expect, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { createImports } from "./imports.svelte";

it("checks conflicts before writes and waits for explicit overwrite target", async () => {
	const transport = createMockTransport();
	const conflict = { id: "existing", name: "Aria", updatedAtMs: "42" };
	const base = { detectedKind: "character" as const, createdPerson: null, createdItems: [], alternateGreetingCount: 0, warnings: [] };
	const preview = vi.spyOn(transport.commands, "tavernPreviewV1").mockResolvedValue([conflict]);
	const command = vi.spyOn(transport.commands, "tavernImportV1").mockResolvedValue(base);
	const imports = createImports(transport, async () => {});
	const pending = imports.run(false, [new File(["{}"], "aria.json")]);
	await vi.waitFor(() => expect(preview).toHaveBeenCalledTimes(1));
	expect(command).not.toHaveBeenCalled();
	await vi.waitFor(() => expect(imports.conflict).toBeTruthy());
	imports.conflict?.answer(conflict);
	await pending;
	expect(command).toHaveBeenCalledTimes(1);
	expect(command).toHaveBeenLastCalledWith(expect.objectContaining({ overwrite: conflict }));
});

it("skips a conflicting file without importing it", async () => {
	const transport = createMockTransport();
	const preview = vi.spyOn(transport.commands, "tavernPreviewV1").mockResolvedValue([{ id: "existing", name: "Aria", updatedAtMs: "42" }]);
	const command = vi.spyOn(transport.commands, "tavernImportV1");
	const imports = createImports(transport, async () => {});
	const pending = imports.run(false, [new File(["{}"], "aria.json")]);
	await vi.waitFor(() => expect(imports.conflict).toBeTruthy());
	imports.conflict?.answer(null);
	await pending;
	expect(preview).toHaveBeenCalledTimes(1);
	expect(command).not.toHaveBeenCalled();
});

it("does not fall back to writing if a linked host lacks read-only preview", async () => {
	const transport = createMockTransport();
	vi.spyOn(transport.commands, "tavernPreviewV1").mockRejectedValue(new Error("unknown command"));
	const command = vi.spyOn(transport.commands, "tavernImportV1");
	const imports = createImports(transport, async () => {});
	const result = await imports.run(false, [new File(["{}"], "aria.json")]);
	expect(result?.failed).toEqual(["aria.json"]);
	expect(command).not.toHaveBeenCalled();
});

it("keeps both cards only after the user chooses add new", async () => {
	const transport = createMockTransport();
	const first = await transport.commands.storyCreatePersonV1({ kind: "character", name: "Unique duplicate", cardJson: '{"description":"old"}' });
	const imports = createImports(transport, async () => {});
	const pending = imports.run(false, [new File(['{"name":"Unique duplicate","description":"new","first_mes":"Hi"}'], "different-name.json")]);
	await vi.waitFor(() => expect(imports.conflict?.matches.map(row => row.id)).toContain(first.id));
	expect((await transport.commands.storyListPeopleV1(false)).filter(p => p.name === "Unique duplicate")).toHaveLength(1);
	imports.conflict?.answer("new");
	await pending;
	const same = (await transport.commands.storyListPeopleV1(false)).filter(p => p.name === "Unique duplicate");
	expect(same).toHaveLength(2);
	expect(same.find(p => p.id === first.id)?.cardJson).toContain("old");
	expect(same.find(p => p.id !== first.id)?.cardJson).toContain("new");
});
