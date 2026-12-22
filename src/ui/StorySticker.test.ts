import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import StorySticker from "./StorySticker.svelte";

it("어떤 이야기든 스티커에 입이 있다", () => {
	for (let i = 0; i < 50; i++) {
		const { container, unmount } = render(StorySticker, { id: `55487b75-6e98-42e2-b9c3-${i}` });
		expect(container.querySelector("path")).toHaveAttribute("d");
		unmount();
	}
});
