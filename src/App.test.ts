import { render, screen } from "@testing-library/svelte";
import { expect, it } from "vitest";
import App from "./App.svelte";

it("renders the Sandcastle 2.0 title", () => {
	render(App);
	expect(screen.getByRole("heading", { name: "Sandcastle 2.0" })).toBeInTheDocument();
});
