import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, it } from "vitest";
import App from "./App.svelte";

it("renders the Sandcastle 2.0 title and opens SettingsPage from the top bar", async () => {
	render(App);
	expect(screen.getByRole("heading", { name: "Sandcastle 2.0" })).toBeInTheDocument();

	await fireEvent.click(screen.getByRole("button", { name: "설정" }));
	expect(screen.getByRole("heading", { name: "공급자" })).toBeInTheDocument();
	expect(screen.getByRole("heading", { name: "예산" })).toBeInTheDocument();
	expect(screen.getByRole("heading", { name: "플러그인" })).toBeInTheDocument();
});
