import { it, expect, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { createImports } from "./imports.svelte";

it("collects all archive collision decisions before any import writes", async () => {
	const transport = createMockTransport();
	const target = { id: "old", name: "Aria", updatedAtMs: "42" };
	const preview = vi.spyOn(transport.commands, "tavernPreviewArchiveV1").mockResolvedValue({ fingerprint: "test", folders: { characters: 1, "chats/aria": 1 }, collisions: [
		{ key: "entry:characters/aria.json", name: "Aria", kind: "character", matches: [target] },
		{ key: "entry:chats/aria/talk.jsonl", name: "Talk", kind: "chat", matches: [{ id: "story-old", name: "Talk", updatedAtMs: "42" }] },
	] });
	const write = vi.spyOn(transport.commands, "tavernImportArchiveCheckedV1");
	const imports = createImports(transport, async () => {});
	const pending = imports.run(false, [new File(["PK"], "archive.zip")]);
	await vi.waitFor(() => expect(imports.scan?.folders.characters).toBe(1));
	expect(write).not.toHaveBeenCalled();
	imports.scan!.answer("merge");
	await vi.waitFor(() => expect(imports.conflict).toBeTruthy());
	expect(preview).toHaveBeenCalledTimes(1);
	expect(write).not.toHaveBeenCalled();
	imports.conflict!.answer(target);
	await vi.waitFor(() => expect(imports.conflict?.kind).toBe("chat"));
	expect(write).not.toHaveBeenCalled();
	imports.conflict!.answer(null);
	await pending;
	expect(write).toHaveBeenCalledTimes(1);
	expect(write.mock.calls[0][0].decisions).toEqual([
		{ key: "entry:characters/aria.json", action: "overwrite", target },
		{ key: "entry:chats/aria/talk.jsonl", action: "skip", target: null },
	]);
});

it("can skip a scanned ZIP or keep all files without opening conflict dialogs", async () => {
	const transport = createMockTransport();
	vi.spyOn(transport.commands, "tavernPreviewArchiveV1").mockResolvedValue({
		fingerprint: "test", folders: { characters: 1 }, collisions: [{ key: "entry:characters/aria.json", name: "Aria", kind: "character", matches: [] }],
	});
	const write = vi.spyOn(transport.commands, "tavernImportArchiveCheckedV1");
	const imports = createImports(transport, async () => {});
	for (const answer of [null, "new"] as const) {
		const pending = imports.run(false, [new File(["PK"], "archive.zip")]);
		await vi.waitFor(() => expect(imports.scan).toBeTruthy());
		expect(write).not.toHaveBeenCalled();
		imports.scan!.answer(answer);
		await pending;
		expect(imports.conflict).toBeNull();
	}
	expect(write).toHaveBeenCalledTimes(1);
	expect(write.mock.calls[0][0].decisions).toEqual([{ key: "entry:characters/aria.json", action: "add_new", target: null }]);
});

it("does not fall back to legacy archive import if preview is unsupported", async () => {
	const transport = createMockTransport();
	vi.spyOn(transport.commands, "tavernPreviewArchiveV1").mockRejectedValue(new Error("unknown command"));
	const checked = vi.spyOn(transport.commands, "tavernImportArchiveCheckedV1");
	const legacy = vi.spyOn(transport.commands, "tavernImportArchiveV1");
	const imports = createImports(transport, async () => {});
	const result = await imports.run(false, [new File(["PK"], "archive.zip")]);
	expect(result?.failed).toEqual(["archive.zip"]);
	expect(checked).not.toHaveBeenCalled();
	expect(legacy).not.toHaveBeenCalled();
});

it("checks a standalone chat title and only adds new when confirmed", async () => {
	const transport = createMockTransport();
	const write = vi.spyOn(transport.commands, "tavernImportChatJsonlV1");
	const file = new File(['{"user_name":"Me","character_name":"Yuna"}\n{}'], "Bookstore Saturday.jsonl");
	const imports = createImports(transport, async () => {});
	const skipped = imports.run(false, [file]);
	await vi.waitFor(() => expect(imports.conflict?.matches).toHaveLength(1));
	imports.conflict!.answer(null);
	await skipped;
	expect(write).not.toHaveBeenCalled();
	const added = imports.run(false, [file]);
	await vi.waitFor(() => expect(imports.conflict?.matches).toHaveLength(1));
	imports.conflict!.answer("new");
	await vi.waitFor(() => expect(imports.asked?.duplicateCount).toBe(1));
	imports.asked!.answer({ personaId: "person-user", characterId: "person-yuna" });
	await added;
	expect(write).toHaveBeenCalledTimes(1);
	expect(write.mock.calls[0][0]).toMatchObject({ title: "Bookstore Saturday" });
	expect(write.mock.calls[0][0].storyId).toBeUndefined();
});


it("reports a successful standalone chat import with explicit missing placeholders", async () => {
	const transport = createMockTransport();
	const write = vi.spyOn(transport.commands, "tavernImportChatJsonlV1");
	const imports = createImports(transport, async () => {});
	const file = new File(['{"user_name":"Reader","character_name":"Missing Card"}\n{}'], "Missing.jsonl");
	const pending = imports.run(false, [file]);
	await vi.waitFor(() => expect(imports.asked).not.toBeNull());
	imports.asked!.answer({ personaId: null, characterId: null });
	const report = await pending;
	expect(write).toHaveBeenCalledWith(expect.objectContaining({ personaId: null, characterId: null }));
	expect(report?.counts.chats).toBe(1);
	expect(report?.counts.warnings).toHaveLength(1);
	expect(report?.failed).toEqual([]);
});


it("sends the explicitly selected chat target and original preview fingerprint through replacement only", async () => {
	const transport=createMockTransport();
	const add=vi.spyOn(transport.commands,"tavernImportChatJsonlV1");
	const replace=vi.spyOn(transport.commands,"tavernReplaceChatJsonlV1");
	const imports=createImports(transport,async()=>{});
	const file=new File(['{"user_name":"Me","character_name":"Yuna"}\n{}'],"Bookstore Saturday.jsonl");
	const pending=imports.run(false,[file]);
	await vi.waitFor(()=>expect(imports.conflict?.matches).toHaveLength(1));
	const target=imports.conflict!.matches[0];
	imports.conflict!.answer(target);
	await vi.waitFor(()=>expect(imports.asked?.replacement).toEqual(target));
	imports.asked!.answer({personaId:"person-user",characterId:"person-yuna"});
	const report=await pending;
	expect(add).not.toHaveBeenCalled();
	expect(replace).toHaveBeenCalledWith(expect.objectContaining({fingerprint:"mock-chat-fingerprint",target,input:expect.objectContaining({title:"Bookstore Saturday",personaId:"person-user",characterId:"person-yuna"})}));
	expect(report?.counts.chats).toBe(1);
});
