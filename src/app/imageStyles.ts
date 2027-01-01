import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { parse } from "./people";
import { metadataOf, type NaiMetadataField } from "./naiMetadata";

/** How drawn pictures look: words for the service, words it should avoid, and examples to know it by. */
export interface ImageStyle {
	text: string;
	negative: string;
	pictures: string[];
	metadata?: NaiMetadataField[];
	vibePicture?: string | null;
}
/** Kept as a document of the library with a mark on it, so that it is backed up, synced, and deleted like one. */
export const isStyle = (item: Item) => item.kind === "document" && item.dataJson.includes('"imageStyle"') && typeof parse(item.dataJson).imageStyle === "object";
export function styleOf(item: Item): ImageStyle {
	const { text, imageStyle } = parse(item.dataJson);
	const { negative, pictures, metadata, vibePicture } = (imageStyle ?? {}) as { negative?: unknown; pictures?: unknown; metadata?: unknown; vibePicture?: unknown };
	return { text: typeof text === "string" ? text : "", negative: typeof negative === "string" ? negative : "", pictures: Array.isArray(pictures) ? pictures.filter(p => typeof p === "string") : [], metadata: metadataOf(metadata), vibePicture: typeof vibePicture === "string" && /^[a-f0-9]{64}$/i.test(vibePicture) ? vibePicture : null };
}
export const styleData = ({ text, negative, pictures, metadata, vibePicture }: ImageStyle) => ({ text, imageStyle: { negative, pictures, ...(metadata?.length ? { metadata } : {}), ...(vibePicture ? { vibePicture } : {}) } });
/** The one the settings hold the words of. */
export const wornStyle = (items: Item[], { imageStyle, imageNegative }: { imageStyle: string; imageNegative: string }) =>
	imageStyle || imageNegative ? items.find(item => ((s: ImageStyle) => s.text === imageStyle && s.negative === imageNegative)(styleOf(item))) : undefined;
