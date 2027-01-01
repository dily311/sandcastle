import { effectiveMessageLook } from "$/app/appearance.svelte";
import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { isNote } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import type { Timeline } from "./timeline.svelte";

const AT_ONCE = 200;

/** The number and the length of each message on screen, for those who want to see them. */
export function createMeasures(app: AppState, id: string, timeline: Timeline) {
	const look = $derived(effectiveMessageLook(app.settings));
	// `caught_up` is on screen, but is not an entry.
	const shown = $derived(look?.showNumber ? timeline.events.filter(e => !isNote(e.kind)) : []);
	/** The number of one entry on screen. The others are counted from it. */
	let known = $state.raw<{ seq: string; number: number } | null>(null);
	const first = $derived(timeline.loaded && timeline.hasMore ? shown[0]?.seq : undefined);
	$effect(() => {
		if (first && first !== untrack(() => known?.seq)) void count(first);
	});
	async function count(seq: string) {
		try {
			const number = await app.commands.storyPositionV1(id, seq);
			if (seq === first) known = { seq, number };
		} catch {
			// A story can be read without its numbers.
		}
	}
	const numbers = $derived.by(() => {
		const at = timeline.hasMore ? shown.findIndex(e => e.seq === known?.seq) : 0;
		if (at < 0) return null;
		const before = timeline.hasMore ? known!.number - at : 1;
		return new Map(shown.map((e, i) => [e.seq, before + i]));
	});

	const tokens = new SvelteMap<string, number>();
	const reader = $derived(app.generation(id));
	const kind = $derived(reader?.profile.providerKind ?? "");
	const model = $derived(reader?.model ?? "");
	const keyOf = (event: StoryEvent) => `${kind}:${model}:${event.seq}:${event.rev}`;
	const asked = new Set<string>();
	$effect(() => {
		if (!look?.showTokens) return;
		const missing = timeline.events.filter(e => e.channel === "scene" && !asked.has(keyOf(e)));
		for (let at = 0; at < missing.length; at += AT_ONCE) void measure(missing.slice(at, at + AT_ONCE));
	});
	async function measure(events: StoryEvent[]) {
		const keys = events.map(keyOf);
		keys.forEach(key => asked.add(key));
		try {
			const counts = await app.commands.tokensCountV1(kind, model, events.map(e => e.body));
			keys.forEach((key, i) => tokens.set(key, counts[i]));
		} catch {
			// Nor does it need these.
		}
	}
	return {
		numberOf: (event: StoryEvent) => numbers?.get(event.seq) ?? null,
		tokensOf: (event: StoryEvent) => (look?.showTokens ? (tokens.get(keyOf(event)) ?? null) : null),
	};
}
