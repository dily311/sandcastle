import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { everything } from "$/app/exporting";
import { isNote } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import type { Timeline } from "./timeline.svelte";

const AT_ONCE = 200;

/** The number and the length of each message on screen, for those who want to see them. */
export function createMeasures(app: AppState, id: string, timeline: Timeline) {
	const look = $derived(app.settings?.messageLook);
	/** Every entry of the story, to know how many came before those that are loaded. */
	let all = $state.raw<bigint[] | null>(null);
	let counting = false;
	$effect(() => {
		if (!look?.showNumber || !timeline.loaded || !timeline.hasMore || all || counting) return;
		counting = true;
		untrack(() => void count());
	});
	async function count() {
		try {
			all = (await everything(app.commands, id)).filter(e => !isNote(e.kind) && app.sees(id, e)).map(e => BigInt(e.seq));
		} catch {
			// A story can be read without its numbers.
		}
	}
	// `caught_up` is on screen, but is not an entry.
	const numbers = $derived.by(() => {
		if (!look?.showNumber) return null;
		const shown = timeline.events.filter(e => !isNote(e.kind));
		if (timeline.hasMore && !all) return null;
		const first = shown[0] && BigInt(shown[0].seq);
		const before = timeline.hasMore && first !== undefined ? all!.filter(seq => seq < first).length : 0;
		return new Map(shown.map((e, i) => [e.seq, before + i + 1]));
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
