import type { Component } from "svelte";

/** A part of the app that comes in its own file, fetched the first time it is shown. */
export interface Lazy<C> {
	readonly component: C | null;
	readonly failed: boolean;
	/** Shares one fetch between all who ask; after a failure the next ask fetches again. */
	load(): Promise<void>;
}

export function lazy<C extends Component<any>>(fetch: () => Promise<{ default: C }>): Lazy<C> {
	let component = $state.raw<C | null>(null);
	let failed = $state(false);
	let pending: Promise<void> | null = null;
	return {
		get component() {
			return component;
		},
		get failed() {
			return failed;
		},
		load() {
			if (component) return Promise.resolve();
			failed = false;
			pending ??= fetch().then(
				module => void (component = module.default),
				() => {
					failed = true;
					pending = null;
				},
			);
			return pending;
		},
	};
}
