import { untrack } from "svelte";
import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { plain } from "./side/moments";
import type { AppState } from "./state.svelte";

export interface Letter {
	channel: string;
	name: string;
	person: Person | undefined;
	text: string;
	count: number;
}
export interface Appointment {
	id: string;
	minute: number;
	label: string;
	place: string;
	person: Person | undefined;
}

/** What is new on the persona's own phone: letters nobody read yet, and what the people on it do today. */
export function createInbox(app: () => AppState) {
	let letters = $state.raw<Letter[]>([]);
	let today = $state.raw<Appointment[]>([]);
	let asked = 0;
	async function load(id: string, persona: string) {
		const mine = ++asked;
		const { commands, person } = app();
		try {
			const [threads, routines] = await Promise.all([commands.surfaceListThreadsV1(id, persona), commands.scheduleListRoutinesV1(id, null)]);
			const fresh = threads.filter(x => (x.surfaceKind === "dm" || x.surfaceKind === "group") && x.unreadCount > 0).toSorted((a, b) => Number(BigInt(b.updatedAtMs) - BigInt(a.updatedAtMs)));
			const lasts = await Promise.all(fresh.map(x => commands.storyTimelinePageV1({ storyId: id, channel: x.channel, viewerIds: [persona], limit: 1 })));
			if (mine !== asked) return;
			letters = fresh.map((x, i) => {
				const other = person(x.participantIds.find(p => p !== persona) ?? null);
				return { channel: x.channel, name: x.surfaceKind === "group" ? x.title : (other?.name ?? x.title), person: other, text: plain(lasts[i].events.at(-1)?.body ?? ""), count: x.unreadCount };
			});
			const now = new Date();
			const minute = now.getHours() * 60 + now.getMinutes();
			// Bit 0 is Monday.
			const day = 1 << ((now.getDay() + 6) % 7);
			today = routines
				.filter(r => r.weekdayMask & day && r.endMinute > minute && r.status !== "sleep" && r.label)
				.toSorted((a, b) => a.startMinute - b.startMinute)
				.map(r => ({ id: r.id, minute: r.startMinute, label: r.label, place: r.place, person: person(r.personId) }));
		} catch {
			// The phone itself says what went wrong when it is opened.
		}
	}
	function look() {
		const { phoneHolder, dailyOf } = app();
		const daily = dailyOf(phoneHolder?.id);
		if (daily && phoneHolder) void load(daily.id, phoneHolder.id);
		else [letters, today] = [[], []];
	}
	return {
		look,
		/** Runs inside an effect, and again whenever the phone changed. */
		follow() {
			void app().changes;
			void app().dailyOf(app().phoneHolder?.id)?.updatedAtMs;
			untrack(look);
		},
		get letters() {
			return letters;
		},
		get today() {
			return today;
		},
		get unread() {
			return letters.reduce((sum, letter) => sum + letter.count, 0);
		},
	};
}
