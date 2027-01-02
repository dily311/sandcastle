import { untrack } from "svelte";
import type { CharacterRoutineV1 as Routine, StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
import { plain } from "./side/moments";
import type { AppState } from "./state.svelte";

/** What fills that day, in order. Bit 0 of the mask is Monday. */
export const routinesOn = (routines: Routine[], day: Date) => routines.filter(r => r.status !== "sleep" && r.weekdayMask & (1 << ((day.getDay() + 6) % 7))).toSorted((a, b) => a.startMinute - b.startMinute);
export const hourOf = (minute: number) => `${String(Math.floor(minute / 60) % 24).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;

/** The unread messages on the phone of a story, and what its people do today. */
export function createToday(app: AppState, story: () => Story | undefined) {
	let threads = $state.raw<Thread[]>([]);
	let routines = $state.raw<Routine[]>([]);
	const now = $derived(story());
	const stamp = $derived(now && `${now.id}:${now.personaId}:${now.updatedAtMs}:${app.changes}:${app.personaEpoch}`);
	async function load() {
		const [at, asked] = [now, stamp];
		if (!at?.personaId) return void ([threads, routines] = [[], []]);
		try {
			const found = await Promise.all([app.commands.surfaceListThreadsV1(at.id, at.personaId), app.commands.scheduleListRoutinesV1(at.id, null)]);
			if (asked === stamp) [threads, routines] = found;
		} catch {
			// The phone itself tells what went wrong.
		}
	}
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	const texts = $derived(
		threads
			.filter(x => x.unreadCount > 0 && (x.surfaceKind === "dm" || x.surfaceKind === "group"))
			.map(x => {
				const person = app.person(x.participantIds.find(id => id !== now?.personaId) ?? null);
				return { channel: x.channel, person, name: x.surfaceKind === "group" ? x.title : (person?.name ?? x.title), body: x.lastMessage ? plain(x.lastMessage.body) : "", count: x.unreadCount };
			}),
	);
	const plans = $derived(routinesOn(routines, now?.clock.driver === "manual" ? new Date(Number(now.clock.effectiveClockAtMs)) : new Date()).map(r => ({ id: r.id, time: hourOf(r.startMinute), what: r.label || r.place, status: r.status, who: app.person(r.personId)?.name ?? "" })));
	return {
		get texts() {
			return texts;
		},
		get plans() {
			return plans;
		},
		get unread() {
			return texts.reduce((sum, x) => sum + x.count, 0);
		},
	};
}
