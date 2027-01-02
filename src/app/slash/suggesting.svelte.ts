import { suggest } from "./commands";

/** The commands that fit what is typed, and the keys that choose among them. */
export function createSuggesting(typed: () => string, channel: () => string, complete: (name: string) => void) {
	const options = $derived(suggest(typed(), channel()));
	let at = $state(0);
	$effect(() => {
		void options.length;
		at = 0;
	});
	return {
		get options() {
			return options;
		},
		get at() {
			return at;
		},
		/** Whether the key was for the list. */
		onkeydown(e: KeyboardEvent): boolean {
			if (!options.length || e.isComposing) return false;
			const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
			// A command that is written in full is ready to go.
			const whole = options.some(o => `/${o.name}` === typed().trim());
			if (step) at = (at + step + options.length) % options.length;
			else if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey && !whole)) complete(options[at].name);
			else return false;
			e.preventDefault();
			return true;
		},
	};
}
