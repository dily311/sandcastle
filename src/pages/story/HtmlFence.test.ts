import { cleanup, render } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { CardNodeV1 as Node } from "$/lib/bindings";
import Rendered from "./Rendered.svelte";

vi.mock("$/app/state.svelte", () => ({
	useApp: () => ({ settings: { externalMedia: false }, person: () => undefined, library: { all: () => [] } }),
}));
afterEach(cleanup);
const word = (text: string): Node => ({ kind: "markdown", text, props: {}, children: [] });
const fence = (html: string) => "```html\n" + html + "\n```";

it("renders before, between and after prose normally, with each complete HTML fence isolated separately", () => {
	const { container } = render(Rendered, { nodes: [word("**Before**\n\n" + fence("<div>First card</div>") + "\n\n*Between*\n\n" + fence("<section>Second card</section>") + "\n\nAfter")] });
	const children = Array.from(container.querySelector(".rendered")!.children);
	expect(children.map(e => e.tagName)).toEqual(["DIV", "IFRAME", "DIV", "IFRAME", "DIV"]);
	expect(children[0].querySelector("strong")).toHaveTextContent("Before");
	expect(children[2].querySelector("em")).toHaveTextContent("Between");
	expect(children[4]).toHaveTextContent("After");
	const first = children[1] as HTMLIFrameElement;
	const second = children[3] as HTMLIFrameElement;
	expect(first.srcdoc).toContain("First card");
	expect(first.srcdoc).not.toContain("Before");
	expect(first.srcdoc).not.toContain("Second card");
	expect(second.srcdoc).toContain("Second card");
	expect(second.srcdoc).not.toContain("After");
	for (const frame of [first, second]) {
		expect(frame).toHaveAttribute("sandbox", "allow-same-origin");
		expect(frame.srcdoc).toContain("Content-Security-Policy");
	}
});

it("keeps unfinished HTML fence as normal code until it closes in a streaming update", async () => {
	const prefix = "**Before**\n\n```html\n<div>Card</div>";
	const { container, rerender } = render(Rendered, { nodes: [word(prefix)] });
	expect(container.querySelector("iframe")).toBeNull();
	expect(container.querySelector("strong")).toHaveTextContent("Before");
	expect(container.querySelector("pre")).toHaveTextContent("<div>Card</div>");
	await rerender({ nodes: [word(prefix + "\n```\n\nAfter")] });
	expect(container.querySelectorAll("iframe")).toHaveLength(1);
	expect(container.querySelector("strong")).toHaveTextContent("Before");
	expect(container.querySelector(".rendered > :last-child")).toHaveTextContent("After");
});

it.each(["```text\n<div>Ordinary code</div>\n```", "```\n<div>Ordinary code</div>\n```", "```xml\n<div>Ordinary code</div>\n```", "````html\n<div>Ordinary code</div>\n```"])("does not render non-HTML or mismatched fences as pages", text => {
	const { container } = render(Rendered, { nodes: [word("Before\n\n" + text)] });
	expect(container.querySelector("iframe")).toBeNull();
	expect(container.querySelector("pre")).toHaveTextContent("<div>Ordinary code</div>");
});

it("preserves standalone legacy HTML and ordinary markdown behavior", async () => {
	const { container, rerender } = render(Rendered, { nodes: [word("<div>Legacy page</div>")] });
	expect(container.querySelector("iframe")?.srcdoc).toContain("Legacy page");
	await rerender({ nodes: [word("**Normal prose** and code `<div>`")] });
	expect(container.querySelector("iframe")).toBeNull();
	expect(container.querySelector("strong")).toHaveTextContent("Normal prose");
	expect(container.querySelector("code")).toHaveTextContent("<div>");
});

it("preserves legacy raw HTML when a normal code sample follows it, without interpreting the code as HTML", () => {
	const { container } = render(Rendered, { nodes: [word("<div>Legacy page</div>\n\n```text\nplain example\n```")] });
	const iframe = container.querySelector("iframe");
	expect(iframe).not.toBeNull();
	expect(iframe?.srcdoc).toContain("<div>Legacy page</div>");
	expect(iframe?.srcdoc).toMatch(/<pre><code[^>]*>plain example/);
	expect(container.querySelectorAll("iframe")).toHaveLength(1);
});

it("still splits explicit HTML fences when raw markup accompanies them", () => {
	const { container } = render(Rendered, { nodes: [word("<div>Outside markup</div>\n\n" + fence("<div>Inside card</div>") + "\n\nAfter")] });
	const frame = container.querySelector("iframe");
	expect(container.querySelectorAll("iframe")).toHaveLength(1);
	expect(frame?.srcdoc).toContain("Inside card");
	expect(frame?.srcdoc).not.toContain("Outside markup");
	expect(container.querySelector(".rendered > :first-child")).toHaveTextContent("Outside markup");
	expect(container.querySelector(".rendered > :last-child")).toHaveTextContent("After");
});
