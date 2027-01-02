import { runSlash, type Place } from "./commands";

/** Runs one script at a time in one place. */
export function createRunner(place: () => Place) {
	let running = $state(false);
	let stopping = false;
	return {
		get running() {
			return running;
		},
		async run(source: string) {
			if (running || place().timeline.writing) return;
			running = true;
			stopping = false;
			await runSlash(source, place(), () => stopping);
			running = false;
		},
		stop() {
			stopping = true;
			if (place().timeline.writing) void place().timeline.stop();
		},
	};
}
export type Runner = ReturnType<typeof createRunner>;
