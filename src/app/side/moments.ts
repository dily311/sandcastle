import { t } from "$/i18n/index.svelte";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { isNote } from "../people";

/** The words of an entry without marks and cards. */
export const plain = (text: string) =>
	text
		.replace(/<sticker>[^<]*<\/sticker>/gi, () => ` ${t("phone.sticker")} `)
		.replace(/<transfer\b[^>]*amount=["']?([\d,]+)[^>]*>/gi, (_, amount: string) => ` ${t("phone.money", { amount: Number(amount.replaceAll(",", "")).toLocaleString() })} `)
		.replace(/<call>/gi, () => ` ${t("call.title")} `)
		.replace(/<[^>]*>/g, " ")
		.replace(/[*_`#>]+/g, "")
		.replace(/\s+/g, " ")
		.trim();

export const isEntry = (e: StoryEvent) => !isNote(e.kind);
