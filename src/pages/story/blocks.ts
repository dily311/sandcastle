import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";

const SCENE = "scene";
const FEED = "feed";
export type TalkKind = "messages" | "call" | "feed";

/** What was said on the phone between two moments of the scene, in one room. */
export interface Talk {
	kind: TalkKind;
	/** Where on the phone it can be read. */
	room: string;
	events: StoryEvent[];
}
export interface Block {
	seq: string;
	/** Place of its first event in the list it was made from. */
	at: number;
	talk: Talk | null;
}

const kindOf = ({ channel, body }: StoryEvent): TalkKind => (channel === FEED ? "feed" : channel.startsWith("call:") || /^<call>[^<]*<\/call>$/i.test(body.trim()) ? "call" : "messages");
/** A call is kept beside the messages of the same people. */
const roomOf = (channel: string) => channel.replace(/^call:/, "dm:");

/** Entries of the scene one by one, and what was said on the phone gathered into one line for each room. `startsAt` tells where a chapter begins, which no line reaches over. */
export function blocksOf(events: StoryEvent[], startsAt: (i: number) => boolean): Block[] {
	const blocks: Block[] = [];
	let run: Block[] = [];
	events.forEach((event, i) => {
		if (event.channel === SCENE || startsAt(i)) run = [];
		if (event.channel === SCENE) return void blocks.push({ seq: event.seq, at: i, talk: null });
		const [kind, room] = [kindOf(event), roomOf(event.channel)];
		const open = run.find(b => b.talk?.kind === kind && b.talk.room === room);
		if (open?.talk) return void open.talk.events.push(event);
		const made: Block = { seq: event.seq, at: i, talk: { kind, room, events: [event] } };
		run.push(made);
		blocks.push(made);
	});
	return blocks;
}
