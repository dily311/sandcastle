const GAUGE_TONES = [
	["accent", "--color-accent"],
	["red", "--color-red-fill"],
	["orange", "--color-orange-fill"],
	["yellow", "--color-yellow-fill"],
	["green", "--color-green-fill"],
	["teal", "--color-teal-fill"],
	["blue", "--color-blue-fill"],
	["purple", "--color-purple-fill"],
	["pink", "--color-pink-fill"],
] as const;

/** What a page that was not written by the app begins with, so that its words look like those around it. */
export function frameLook(): string {
	const style = getComputedStyle(document.documentElement);
	const read = (name: string) => style.getPropertyValue(name).trim();
	const tones = GAUGE_TONES.map(([tone, token]) => `.sc-gauge[data-tone="${tone}"]{--sc-gauge-fill:${read(token)}}`).join("");
	return `<style>html{color:${read("--color-text")};font:${read("--text-story")};overflow:hidden;overflow-wrap:anywhere}body{margin:0;display:flow-root}img,video{max-width:100%}audio{width:100%}button[data-external]{padding:${read("--space-8")} ${read("--space-12")};border:0;border-radius:${read("--radius-control")};background:${read("--color-selected")};color:inherit;font:${read("--text-body")};text-align:left;cursor:pointer}.sc-gauge{display:inline-flex;align-items:center;width:100%;min-width:0;vertical-align:middle;--sc-gauge-fill:${read("--color-accent")}}.sc-gauge-track{display:block;width:100%;height:${read("--height-meter")};overflow:hidden;border-radius:${read("--radius-round")};background:${read("--color-line")}}.sc-gauge-fill{display:block;height:100%;border-radius:inherit;background:var(--sc-gauge-fill)}${tones}</style>`;
}
