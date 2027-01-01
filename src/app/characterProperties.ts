import { parse } from "./people";

export const propertyTypes = ["text", "list", "date"] as const;
export type PropertyType = (typeof propertyTypes)[number];
export type UserProperty = { id: string; name: string } & ({ type: "text" | "date"; value: string } | { type: "list"; value: string[] });
export interface CharacterProperties {
	tags: string[];
	documents: string[];
	fields: UserProperty[];
}
export const MAX_FIELDS = 32;
export const MAX_DOCUMENTS = 64;
export const MAX_NAME = 80;
export const MAX_TEXT = 1000;
const MAX_LIST = 32;
const MAX_TAG = 100;
const record = (x: unknown): Record<string, unknown> => x && typeof x === "object" && !Array.isArray(x) ? x as Record<string, unknown> : {};
const unique = (values: unknown, limit: number, max: number): string[] => {
	if (!Array.isArray(values)) return [];
	return [...new Set(values.filter((x): x is string => typeof x === "string").map(x => x.trim().slice(0, max)).filter(Boolean))].slice(0, limit);
};
export const listValue = (text: string) => unique(text.split(/[,\n]/), MAX_LIST, MAX_TAG);
export const validDate = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value) && Number.isFinite(Date.parse(value + "T00:00:00Z")) && new Date(value + "T00:00:00Z").toISOString().slice(0, 10) === value;

function normalized(value: unknown): CharacterProperties {
	const raw = record(value);
	const fields: UserProperty[] = [];
	const ids = new Set<string>(), names = new Set<string>();
	for (const item of Array.isArray(raw.fields) ? raw.fields : []) {
		if (fields.length >= MAX_FIELDS) break;
		const p = record(item);
		const id = typeof p.id === "string" ? p.id.slice(0, 128) : "";
		const name = typeof p.name === "string" ? p.name.trim().slice(0, MAX_NAME) : "";
		if (!id || !name || ids.has(id) || names.has(name.toLocaleLowerCase())) continue;
		let field: UserProperty;
		if (p.type === "list") field = { id, name, type: "list", value: unique(p.value, MAX_LIST, MAX_TAG) };
		else if (p.type === "date") field = { id, name, type: "date", value: typeof p.value === "string" && validDate(p.value) ? p.value : "" };
		else if (p.type === "text") field = { id, name, type: "text", value: typeof p.value === "string" ? p.value.slice(0, MAX_TEXT) : "" };
		else continue;
		fields.push(field);
		ids.add(id);
		names.add(name.toLocaleLowerCase());
	}
	return { tags: unique(raw.tags, MAX_LIST, MAX_TAG), documents: unique(raw.documents, MAX_DOCUMENTS, 128), fields };
}

/** User's organization only, not card fields, imported tags or AI-facing documents. */
export const propertiesOf = (person: { metaJson: string }): CharacterProperties => normalized(parse(person.metaJson).userProperties);
export const withProperties = (person: { metaJson: string }, patch: Partial<CharacterProperties>): string =>
	JSON.stringify({ ...parse(person.metaJson), userProperties: normalized({ ...propertiesOf(person), ...patch }) });
