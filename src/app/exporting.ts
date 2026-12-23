import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story, commands as Commands } from "$/lib/bindings";
import { saveFile } from "./files";
import { isNote } from "./people";

export const formats = ["jsonl", "md", "txt"] as const;
export type Format = (typeof formats)[number];

const PAGE = 500;
export async function everything(commands: typeof Commands, storyId: string): Promise<StoryEvent[]> {
	const events: StoryEvent[] = [];
	let afterSeq: string | null = "0";
	while (afterSeq) {
		const page = await commands.storyTimelinePageV1({ storyId, afterSeq, limit: PAGE });
		events.push(...page.events);
		afterSeq = page.hasMore ? page.nextAfterSeq : null;
	}
	return events;
}
/** The story as a person would read it: what the persona saw, without the bookkeeping. */
export function asText(story: Story, events: StoryEvent[], format: "md" | "txt", sees: (e: StoryEvent) => boolean): string {
	const read = events.filter(e => !isNote(e.kind) && sees(e));
	const name = (e: StoryEvent) => (e.actorName ? (format === "md" ? `**${e.actorName}**\n\n` : `${e.actorName}: `) : "");
	return [format === "md" ? `# ${story.title}` : story.title, ...read.map(e => name(e) + e.body)].join("\n\n") + "\n";
}
export async function exportStory(commands: typeof Commands, story: Story, format: Format, sees: (e: StoryEvent) => boolean, includeReasoning: boolean): Promise<void> {
	if (format === "jsonl") {
		const file = await commands.tavernExportChatJsonlV1({ storyId: story.id, includeReasoning });
		return saveFile(file.fileName, new Blob([Uint8Array.from(atob(file.payloadBase64), c => c.charCodeAt(0))], { type: file.mimeType }));
	}
	const text = asText(story, await everything(commands, story.id), format, sees);
	const stem = story.title.replace(/[\\/:*?"<>|\p{Cc}]/gu, "_").trim() || "story";
	return saveFile(`${stem}.${format}`, new Blob([text], { type: format === "md" ? "text/markdown" : "text/plain" }));
}
