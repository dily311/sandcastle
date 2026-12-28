import { pick } from "$/app/files";
import type { Library } from "$/app/library.svelte";

/** Kinds that are texts of the person, brought in and sent out as plain files. */
export type Writing = "document" | "user_script";
const read = (dataJson: string): Record<string, unknown> => {
	try {
		const data = JSON.parse(dataJson);
		return data && typeof data === "object" && !Array.isArray(data) ? data : {};
	} catch {
		return {};
	}
};
const text = (value: unknown) => (typeof value === "string" ? value : "");
export const documentOf = (item: { dataJson: string }) => ({ text: text(read(item.dataJson).text) });
export function scriptOf(item: { dataJson: string }) {
	const { code, about } = read(item.dataJson);
	return { code: text(code), about: text(about) };
}
/** A script from elsewhere comes in switched off, to be read first. */
export const writingFiles: Record<Writing, string> = { document: ".txt,.md", user_script: ".txt,.json" };
export async function bringWritings(library: Library, kind: Writing, given?: File[]) {
	const made = [];
	for (const file of given ?? (await pick(writingFiles[kind], true))) {
		const [name, words] = [file.name.replace(/\.[^.]+$/, "").trim() || file.name, await file.text()];
		const found = kind === "user_script" && /\.json$/i.test(file.name) ? scriptOf({ dataJson: words }) : null;
		const item = await library.add(kind, name, kind === "document" ? { text: words } : (found ?? { code: words, about: "" }));
		if (item) made.push(kind === "user_script" ? ((await library.save(item, { enabled: false })) ?? item) : item);
	}
	return made;
}
/** What the file of one is called and holds. */
export const fileOf = (kind: Writing, item: { name: string; dataJson: string }): [string, Blob] => {
	const name = item.name.replace(/[\\/:*?"<>|]/g, "_");
	return kind === "document" ? [`${name}.md`, new Blob([documentOf(item).text], { type: "text/markdown" })] : [`${name}.json`, new Blob([JSON.stringify({ name: item.name, ...scriptOf(item) }, null, 2)], { type: "application/json" })];
};
