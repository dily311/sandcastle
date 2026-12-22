import "@testing-library/jest-dom/vitest";
import { vi } from "vitest";

// jsdom has neither of these.
let narrow = false;
export function setNarrow(value: boolean) {
	narrow = value;
}
window.matchMedia = vi.fn((query: string) => ({
	media: query,
	// Without motion, drawers arrive at once.
	matches: query.includes("reduced-motion") || (query.includes("max-width") && narrow),
	addEventListener: () => {},
	removeEventListener: () => {},
})) as unknown as typeof window.matchMedia;
HTMLDialogElement.prototype.showModal ??= function () {
	this.open = true;
};
HTMLDialogElement.prototype.close ??= function () {
	this.open = false;
	this.dispatchEvent(new Event("close"));
};
