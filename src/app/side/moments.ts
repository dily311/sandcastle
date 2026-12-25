import { t } from "$/i18n/index.svelte";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { isNote } from "../people";

/** Strips hidden state, recall, and note tags (including trailing partial tags). */
export const stripTags = (text: string) =>
	text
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
