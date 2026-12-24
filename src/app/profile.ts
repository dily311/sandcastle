import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { cardText, introOf } from "./people";
import { plain } from "./side/moments";

const SHORT = 60;
/** A few words that stand beside a name: how what is said about someone begins. */
export function taglineOf(person: Person): string {
	const text = introOf(person) || cardText(person, "description");
	const line = text.split("\n").map(plain).find(Boolean) ?? "";
	return line.length <= SHORT ? line : (/^.+?[.!?…。](?=\s|$)/u.exec(line)?.[0] ?? line);
}
/** Text as its maker parted it with headings. What comes before the first one has no title. */
export function partsOf(text: string): { title: string; text: string }[] {
	const parts = [{ title: "", text: "" }];
	for (const line of text.split("\n")) {
		const title = /^#{1,3}\s+(.+?)\s*#*\s*$/.exec(line)?.[1];
		if (title) parts.push({ title: plain(title), text: "" });
		else parts.at(-1)!.text += `${line}\n`;
	}
	return parts.map(p => ({ ...p, text: p.text.trim() })).filter(p => p.text);
}
