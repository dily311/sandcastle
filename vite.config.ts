import { svelteTesting } from "@testing-library/svelte/vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import path from "node:path";
import process from "node:process";
import { defineConfig } from "vitest/config";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
	plugins: [svelte(), svelteTesting()],
	build: {
		cssCodeSplit: true,
		rolldownOptions: { input: { main: "index.html", shimeji: "shimeji.html", musicWidget: "music-widget.html" } },
	},
	test: {
		environment: "jsdom",
		setupFiles: ["./vitest.setup.ts"],
		exclude: ["**/node_modules/**", "**/dist/**", "**/target/**", "**/.claude/worktrees/**"],
	},
	resolve: {
		alias: {
			$: path.resolve(import.meta.dirname, "./src"),
		},
	},
	clearScreen: false,
	server: {
		cors: true,
		port: 1420,
		strictPort: true,
		host: host || false,
		hmr: host
			? {
					protocol: "ws",
					host,
					port: 1421,
				}
			: undefined,
		watch: {
			ignored: ["**/src-tauri/**", "**/target/**", "**/crates/**", "**/.claude/worktrees/**"],
		},
	},
});
