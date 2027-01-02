import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../vitest.setup";
import { t } from "$/i18n/index.svelte";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/characters/person-yuna");
	localStorage.clear();
	setNarrow(false);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("manages character-only properties without changing the AI card, imported tags or intro", async () => {
	const transport = createMockTransport();
	const { commands } = transport;
	const id = "person-yuna";
	const original = (await commands.storyListPeopleV1(false)).find(p => p.id === id)!;
	await commands.storyUpdatePersonV1({ id, metaJson: JSON.stringify({ ...JSON.parse(original.metaJson), creator_notes: "Existing intro", tags: ["Imported"], favorite: true }) });
	const doc = await commands.libraryUpsertV1({ kind: "document", name: "User notes", scope: "global", scopeId: null, enabled: true, sortOrder: 0, dataJson: JSON.stringify({ text: "Private document content" }) });
	const save = vi.spyOn(commands, "storyUpdatePersonV1");
	const current = async () => (await commands.storyListPeopleV1(false)).find(p => p.id === id)!;
	render(App, { transport });
	const props = within(await screen.findByRole("region", { name: "속성" }, { timeout: 15000 }));
	expect(props.getByText("생성일")).toBeInTheDocument();
	expect(props.getByText(t("nav.stories"))).toBeInTheDocument();
	expect(props.getByText(t("card.description"))).toBeInTheDocument();
	expect(props.getByText("태그")).toBeInTheDocument();
	await fireEvent.click(props.getByRole("button", { name: t("properties.editTags") }));
	let d = within(await screen.findByRole("form"));
	expect(screen.queryByRole("dialog")).toBeNull();
	await fireEvent.input(d.getByRole("textbox", { name: "값" }), { target: { value: "Private tag, Private tag, Second" } });
	await fireEvent.click(d.getByRole("button", { name: t("common.save") }));
	await waitFor(() => expect(props.getByText("Private tag")).toBeInTheDocument());

	await fireEvent.click(props.getByRole("button", { name: "속성 추가" }));
	d = within(await screen.findByRole("form"));
	await fireEvent.input(d.getByRole("textbox", { name: "이름" }), { target: { value: "Private category" } });
	await fireEvent.input(d.getByRole("textbox", { name: "값" }), { target: { value: "Synthetic private sentinel" } });
	await fireEvent.click(d.getByRole("button", { name: t("common.save") }));
	expect(await props.findByText("Synthetic private sentinel")).toBeInTheDocument();

	await fireEvent.click(props.getByRole("button", { name: /문서 연결/ }));
	await fireEvent.click(await screen.findByRole("option", { name: "User notes" }));
	expect(await props.findByRole("button", { name: "User notes" })).toBeInTheDocument();
	await waitFor(async () => expect(JSON.parse((await current()).metaJson).userProperties.documents).toEqual([doc.id]));
	const stored = await current();
	expect(stored.cardJson).toBe(original.cardJson);
	expect(JSON.parse(stored.metaJson)).toMatchObject({ creator_notes: "Existing intro", tags: ["Imported"], favorite: true, userProperties: { tags: ["Private tag", "Second"], fields: [{ name: "Private category", type: "text", value: "Synthetic private sentinel" }], documents: [doc.id] } });
	expect(save.mock.calls.every(([input]) => input.cardJson === undefined)).toBe(true);
	expect(stored.metaJson).not.toContain("Private document content");

	cleanup();
	render(App, { transport });
	const reopened = within(await screen.findByRole("region", { name: "속성" }, { timeout: 15000 }));
	expect(reopened.getByText("Synthetic private sentinel")).toBeInTheDocument();
	await fireEvent.click(reopened.getByRole("button", { name: "속성 편집: Private category" }));
	d = within(await screen.findByRole("form"));
	await fireEvent.input(d.getByRole("textbox", { name: "값" }), { target: { value: "Updated value" } });
	await fireEvent.click(d.getByRole("button", { name: t("common.save") }));
	expect(await reopened.findByText("Updated value")).toBeInTheDocument();
	await fireEvent.click(reopened.getByRole("button", { name: "속성 삭제: Private category" }));
	await waitFor(async () => expect(JSON.parse((await current()).metaJson).userProperties.fields).toEqual([]));
	expect(reopened.queryByText("Updated value")).toBeNull();
}, 25000);

it("supports list and date fields and removes document links without deleting documents", async () => {
	const transport = createMockTransport();
	const { commands } = transport;
	const id = "person-yuna";
	const doc = await commands.libraryUpsertV1({ kind: "document", name: "Linked document", scope: "global", scopeId: null, enabled: true, sortOrder: 0, dataJson: "{}" });
	const other = await commands.libraryUpsertV1({ kind: "document", name: "Other story document", scope: "story", scopeId: "story-root", enabled: true, sortOrder: 0, dataJson: "{}" });
	render(App, { transport });
	const props = within(await screen.findByRole("region", { name: "속성" }, { timeout: 15000 }));
	async function add(name: string, type: string, value: string) {
		await fireEvent.click(props.getByRole("button", { name: "속성 추가" }));
		const d = within(await screen.findByRole("form"));
		await fireEvent.input(d.getByRole("textbox", { name: "이름" }), { target: { value: name } });
		await fireEvent.change(d.getByRole("combobox", { name: "유형" }), { target: { value: type } });
		await fireEvent.input(d.getByLabelText("값"), { target: { value } });
		await fireEvent.click(d.getByRole("button", { name: t("common.save") }));
		await waitFor(() => expect(screen.queryByRole("form")).toBeNull());
	}
	await add("Collection", "list", "A, B, A");
	await add("Review date", "date", "2027-01-12");
	expect(await props.findByText("2027-01-12")).toBeInTheDocument();
	await fireEvent.click(props.getByRole("button", { name: /문서 연결/ }));
	expect(screen.queryByRole("option", { name: other.name })).toBeNull();
	await fireEvent.click(await screen.findByRole("option", { name: doc.name }));
	await fireEvent.click(await props.findByRole("button", { name: "문서 연결 해제: Linked document" }));
	await waitFor(async () => {
		const person = (await commands.storyListPeopleV1(false)).find(p => p.id === id)!;
		expect(JSON.parse(person.metaJson).userProperties).toMatchObject({
			fields: [{ name: "Collection", type: "list", value: ["A", "B"] }, { name: "Review date", type: "date", value: "2027-01-12" }],
			documents: [],
		});
	});
	expect((await commands.libraryListV1("document", false)).some(d => d.id === doc.id)).toBe(true);
});

it("edits only the AI description from the same inline property list, cancels drafts, and opens a separate full editor", async () => {
	const transport = createMockTransport();
	const id = "person-yuna";
	const { commands } = transport;
	const original = (await commands.storyListPeopleV1(false)).find(p => p.id === id)!;
	await commands.storyUpdatePersonV1({ id, metaJson: JSON.stringify({ ...JSON.parse(original.metaJson), userProperties: { tags: ["private"], documents: [], fields: [] }, creator_notes: "Intro only" }) });
	render(App, { transport });
	const props = within(await screen.findByRole("region", { name: t("properties.title") }, { timeout: 15000 }));
	await fireEvent.click(props.getByRole("button", { name: /설명 편집/ }));
	const form = within(await screen.findByRole("form"));
	expect(screen.queryByRole("dialog")).toBeNull();
	const description = form.getByRole("textbox");
	expect(description).toHaveFocus();
	await fireEvent.input(description, { target: { value: "discard this draft" } });
	await fireEvent.keyDown(description, { key: "Escape", code: "Escape" });
	await waitFor(() => expect(screen.queryByRole("form")).toBeNull());
	expect((await commands.storyListPeopleV1(false)).find(p => p.id === id)!.cardJson).toBe(original.cardJson);
	await fireEvent.click(props.getByRole("button", { name: /설명 편집/ }));
	const edit = within(await screen.findByRole("form"));
	await fireEvent.input(edit.getByRole("textbox"), { target: { value: "New AI-facing description" } });
	await fireEvent.click(edit.getByRole("button", { name: t("common.save") }));
	await waitFor(async () => {
		const saved = (await commands.storyListPeopleV1(false)).find(p => p.id === id)!;
		expect(saved.cardJson).toContain("New AI-facing description");
		expect(JSON.parse(saved.metaJson)).toMatchObject({ userProperties: { tags: ["private"], documents: [], fields: [] }, creator_notes: "Intro only" });
		expect(saved.cardJson).not.toContain("private");
	});
	const main = within(screen.getByRole("main"));
	const intro = within(main.getByRole("tabpanel", { name: t("people.introText") }));
	expect(intro.getByRole("button", { name: t("people.editIntro") })).toBeInTheDocument();
	await fireEvent.click(main.getByRole("button", { name: t("people.edit") }));
	await waitFor(() => expect(location.hash).toBe("#/characters/person-yuna/edit"));
	expect(await main.findByRole("region", { name: t("card.basics") })).toBeInTheDocument();
	expect(main.queryByRole("region", { name: t("properties.title") })).toBeNull();
	expect(main.queryByRole("tab", { name: t("people.introText") })).toBeNull();
	await fireEvent.input(main.getByRole("textbox", { name: t("card.description") }), { target: { value: "Last full-editor text" } });
	await fireEvent.click(main.getByRole("button", { name: "완료" }));
	await waitFor(() => expect(location.hash).toBe("#/characters/person-yuna"));
	expect(await main.findByRole("region", { name: t("properties.title") })).toBeInTheDocument();
	await waitFor(async () => expect((await commands.storyListPeopleV1(false)).find(p => p.id === id)?.cardJson).toContain("Last full-editor text"));
}, 25000);

it("retains an inline draft on save failure and retries without adding a duplicate property", async () => {
	const transport = createMockTransport();
	const { commands } = transport;
	render(App, { transport });
	const props = within(await screen.findByRole("region", { name: t("properties.title") }, { timeout: 15000 }));
	await fireEvent.click(props.getByRole("button", { name: t("properties.add") }));
	const form = within(await screen.findByRole("form"));
	await fireEvent.input(form.getByRole("textbox", { name: t("properties.name") }), { target: { value: "Retry property" } });
	await fireEvent.input(form.getByRole("textbox", { name: t("properties.value") }), { target: { value: "Draft to retain" } });
	vi.spyOn(commands, "storyUpdatePersonV1").mockRejectedValueOnce({ code: "VALIDATION" });
	await fireEvent.click(form.getByRole("button", { name: t("common.save") }));
	await screen.findByRole("alert");
	expect(screen.getByRole("form")).toBeInTheDocument();
	expect(form.getByRole("textbox", { name: t("properties.value") })).toHaveValue("Draft to retain");
	await fireEvent.click(form.getByRole("button", { name: t("common.save") }));
	await waitFor(() => expect(screen.queryByRole("form")).toBeNull());
	const person = (await commands.storyListPeopleV1(false)).find(p => p.id === "person-yuna")!;
	expect(JSON.parse(person.metaJson).userProperties.fields).toEqual([expect.objectContaining({ name: "Retry property", type: "text", value: "Draft to retain" })]);
}, 25000);
