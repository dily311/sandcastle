import "../lib/design/themes/typefaces";
import "../lib/design/tokens/index.css";
import "../styles/base.css";
import { mount } from "svelte";
import App from "../app/App.svelte";
import { watchEnvironment } from "../lib/design/tokens/environment";
import { createMockTransport } from "../lib/ipc/transport";
import { audit, type Finding, gapsOf, startOf } from "./layoutAudit";

const wait = (ms: number) => new Promise(done => setTimeout(done, ms));
const pages = ["", "stories", "characters", "personas", "library", "world", "settings/general", "settings/theme", "settings/theme/gallery", "settings/providers", "settings/presets", "settings/budget", "settings/chat", "settings/status", "settings/quick", "settings/regex", "settings/cards", "settings/styles", "settings/phone", "settings/stickers", "settings/sync", "settings/data", "settings/data/trash"];
const listed = ["stories", "characters", "personas"];

async function fill({ commands }: ReturnType<typeof createMockTransport>) {
	for (const [i, title] of ["문 없는 열쇠", "되돌아온 편지", "막차가 떠난 뒤"].entries()) {
		const made = await commands.storyCreateV1({ title, personaId: "person-me", clockDriver: "manual", initialClockAtMs: "0", metaJson: JSON.stringify(i ? {} : { pinned: true }) });
		await commands.storyAppendEventV1({ storyId: made.id, channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me"], body: "봉투 위의 글자는 물에 번졌다." });
	}
	for (const id of ["person-yuna", "person-minji"]) await commands.storyAddCastMemberV1("story-root", id);
	await commands.storyVariablesSetV1("story-root", [{ key: "호감도", valueJson: "30" }], "scene", null, "1", "1");
	const add = (kind: "status_panel" | "quick_reply" | "document", name: string, data: unknown) => commands.libraryUpsertV1({ kind, name, scope: "global", scopeId: null, enabled: true, sortOrder: 0, dataJson: JSON.stringify(data) });
	await add("status_panel", "기본 상태창", { variables: [], template: "" });
	await add("quick_reply", "자주 쓰는 답", { name: "a", entries: [], autoSend: false });
	await add("document", "설정 메모", { text: "등대는 섬의 북쪽에 있다." });
	await add("document", "수채화", { text: "watercolor", imageStyle: { negative: "", pictures: [] } });
}

/** Visits every page and side panel, and tells what does not stand in line. */
async function run(): Promise<{ findings: Finding[]; starts: Record<string, number>; gaps: Record<string, number[]> }> {
	localStorage.clear();
	watchEnvironment();
	const transport = createMockTransport();
	await fill(transport);
	location.hash = "#/stories";
	mount(App, { target: document.getElementById("app")!, props: { transport } });
	await document.fonts.ready;
	await wait(1200);
	const findings: Finding[] = [];
	const starts: Record<string, number> = {};
	const gaps: Record<string, number[]> = {};
	const look = (where: string, column: Element | null) => {
		if (!column) return void findings.push({ where, what: "missing", by: 0, detail: "" });
		findings.push(...audit(where, column));
		starts[where] = startOf(column);
		gaps[where] = gapsOf(column);
	};
	const page = () => document.querySelector("[data-region=main] .settings .section") ?? document.querySelector("[data-region=main] > div");
	for (const hash of pages) {
		location.hash = `#/${hash}`;
		await wait(350);
		look(hash, page());
		if (listed.includes(hash)) {
			const flip = document.querySelector<HTMLElement>('main [aria-label="목록으로 보기"], main [aria-label="카드로 보기"]');
			flip?.click();
			await wait(150);
			look(`${hash} (다른 모양)`, page());
		}
	}
	location.hash = "#/story/story-root";
	await wait(800);
	for (const tab of document.querySelectorAll<HTMLElement>("aside [role=tab]")) {
		const label = tab.getAttribute("aria-label")!;
		tab.click();
		await wait(400);
		if (label !== "폰") look(`패널 ${label}`, document.querySelector("aside [role=tabpanel] > *"));
	}
	document.querySelector<HTMLElement>("aside [role=tab]")?.click();
	const field = document.querySelector<HTMLTextAreaElement>("main form textarea");
	if (field) {
		field.value = "/agent";
		field.dispatchEvent(new Event("input", { bubbles: true }));
		await wait(100);
		field.form!.requestSubmit();
		await wait(400);
	}
	look("에이전트", document.querySelector("main .agent"));
	// Titles stand as far down on every page, and so does the first line of every panel.
	for (const [kind, near] of [["settings/", 1], ["패널 ", 1]] as const) {
		const of = Object.entries(starts).filter(([where]) => where.startsWith(kind));
		const usual = of.map(([, top]) => top).toSorted((a, b) => a - b)[Math.floor(of.length / 2)];
		for (const [where, top] of of) if (Math.abs(top - usual) > near) findings.push({ where, what: "start", by: top - usual, detail: "" });
	}
	return { findings, starts, gaps };
}
const done = run();
(window as { layout?: typeof done }).layout = done;
const report = new URLSearchParams(location.search).get("report");
if (report) void done.catch(error => ({ error: String(error?.stack ?? error) })).then(said => fetch(`/layout-report/${report}`, { method: "POST", body: JSON.stringify(said) }));
