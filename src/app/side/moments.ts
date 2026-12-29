import { t } from "$/i18n/index.svelte";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { isNote } from "../people";
import { bgmTagAt, isBgmHead, mayBecomeBgm } from "../music";

/** Only a complete `<bgm>` is hidden, so a stray one in finished prose keeps the words after it. While streaming, a tail that may still become one is hidden too. */
function stripBgm(text: string, streaming: boolean) {
	let out = "";
	let i = 0;
	while (i < text.length) {
		const lt = text.indexOf("<", i);
		if (lt < 0) return out + text.slice(i);
		const before = text.slice(i, lt);
		if (isBgmHead(text.slice(lt))) {
			const tag = bgmTagAt(text, lt);
			if (tag) {
				out += before.replace(/[ \t]+$/, "");
				i = tag.end;
				continue;
			}
			if (streaming && mayBecomeBgm(text, lt)) return out + before.replace(/[ \t]+$/, "");
		} else if (streaming && /^<\/?(?:b|bg|bgm(?:[/\s][^>]*)?)$/i.test(text.slice(lt))) {
			return out + before.replace(/[ \t]+$/, "");
		}
		out += text.slice(i, lt + 1);
		i = lt + 1;
	}
	return out;
}

/** Strips hidden state, recall, note, and music tags (including trailing partial tags). */
export const stripTags = (text: string, streaming = false) =>
	stripBgm(text, streaming)
		.replace(/<(updatevar|recall|note)(?=[\s/>]|$)[^>]*?(?:\/>|>[\s\S]*?(?:<\/\1\s*>|$))/gi, "")
		.replace(/\{\{(?:setvar|addvar|incvar|decvar)::[^}]*\}\}/gi, "")
		.replace(/<\/?(?:(?:updatevar|recall|note)(?:[\s/][^>]*)?|u(?:p(?:d(?:a(?:t(?:e(?:v(?:a(?:r)?)?)?)?)?)?)?)?|r(?:e(?:c(?:a(?:l(?:l)?)?)?)?)?|n(?:o(?:t(?:e)?)?)?)?$/i, "")
		.trimEnd();

/** The words of an entry without marks and cards. */
export const plain = (text: string) =>
	stripTags(text)
		.replace(/<sticker>[^<]*<\/sticker>/gi, () => ` ${t("phone.sticker")} `)
		.replace(/<transfer\b[^>]*amount=["']?([\d,]+)[^>]*>/gi, (_, amount: string) => ` ${t("phone.money", { amount: Number(amount.replaceAll(",", "")).toLocaleString() })} `)
		.replace(/<call>/gi, () => ` ${t("call.title")} `)
		.replace(/<[^>]*>/g, " ")
		.replace(/[*_`#>]+/g, "")
		.replace(/\s+/g, " ")
		.trim();

export const isEntry = (e: StoryEvent) => !isNote(e.kind);
