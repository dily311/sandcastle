import { installThemeStyles } from "../lib/design/themes/load";
import { mount } from "svelte";
import App from "../app/App.svelte";
import { watchEnvironment } from "../lib/design/tokens/environment";
import { createMockTransport } from "../lib/ipc/mockTransport";
import { audit, type Finding, gapsOf, startOf } from "./layoutAudit";

installThemeStyles();
const wait = (ms: number) => new Promise(done => setTimeout(done, ms));
/** Pages come in files of their own: waits until what is asked for is on the page, with its fonts, and has been drawn. */
async function until(ready: () => unknown, limit = 8000) {
	const end = performance.now() + limit;
	while (!ready() && performance.now() < end) await wait(50);
	await document.fonts.ready;
	await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
}
const pages = ["", "stories", "characters", "personas", "library", "world", "settings/general", "settings/theme", "settings/theme/gallery", "settings/providers", "settings/presets", "settings/budget", "settings/chat", "settings/status", "settings/quick", "settings/regex", "settings/cards", "settings/styles", "settings/phone", "settings/stickers", "settings/sync", "settings/link", "settings/data", "settings/data/trash"];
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
	await commands.appSettingsSetV1({ gameEnabled: true, music: { ...(await commands.appSettingsGetV1()).music, allowYoutubeEmbed: true } });
	const folder = await commands.musicFolderAddV1("C:\\Music\\여름 바다 OST 모음집 — 아주 긴 폴더 이름", true);
	await commands.musicFolderRescanV1(folder.id);
	const song = await commands.musicTrackAddYoutubeV1("https://youtu.be/dQw4w9WgXcQ?t=90", "비 오는 밤의 아주 긴 곡 제목이 윗줄을 넘치지 않는지");
	await commands.musicPlaylistUpsertV1(null, "전투", [song.id]);
	await commands.storyUpdateV1({ id: "story-root", metaPatchJson: JSON.stringify({ bgm: { enabled: true, autoSwitch: true, defaultTrackId: null, defaultPlaylistId: null, defaultFallback: null, cues: [{ label: "전투", mood: "칼이 부딪히는 긴박한 순간", trackId: song.id, fallback: null }] } }), expectedVisibilityEpoch: null, expectedRestoreGeneration: null });
	await commands.storyUpdateV1({ id: "story-root", metaPatchJson: JSON.stringify({ game: { version: 1, variables: [{ key: "호감도", type: "number", initial: "30", show: "relation", visibility: "public" }, { key: "가방", type: "list", initial: '["목도리"]', show: "bag", visibility: "private" }], placeAliases: { "그 카페": "아주 긴 이름을 가진 바닷가의 작은 카페" } } }), expectedVisibilityEpoch: null, expectedRestoreGeneration: null });
}
/** Whether the bar at the top holds all it shows. */
function header(where: string, findings: Finding[]) {
	const bar = document.querySelector("[data-region=header]");
	if (!bar) return void findings.push({ where, what: "missing", by: 0, detail: "" });
	if (bar.scrollWidth > bar.clientWidth + 1) findings.push({ where, what: "overflow", by: bar.scrollWidth - bar.clientWidth, detail: "header" });
	const box = bar.getBoundingClientRect();
	for (const one of bar.querySelectorAll("button")) {
		const own = one.getBoundingClientRect();
		if (own.width && (own.right > box.right + 1 || own.left < box.left - 1)) findings.push({ where, what: "overflow", by: Math.round(Math.max(own.right - box.right, box.left - own.left)), detail: one.getAttribute("aria-label") ?? "" });
	}
}

/** Visits every page and side panel, and tells what does not stand in line. */
async function run(): Promise<{ findings: Finding[]; starts: Record<string, number>; gaps: Record<string, number[]> }> {
	localStorage.clear();
	watchEnvironment();
	const transport = createMockTransport();
	await fill(transport);
	location.hash = "#/stories";
	mount(App, { target: document.getElementById("app")!, props: { transport } });
	await wait(1200);
	await until(() => document.querySelector("[data-region=main] > div"));
	const findings: Finding[] = [];
	const starts: Record<string, number> = {};
	const gaps: Record<string, number[]> = {};
	const look = (where: string, column: Element | null) => {
		if (!column) return void findings.push({ where, what: "missing", by: 0, detail: "" });
		findings.push(...audit(where, column));
		starts[where] = startOf(column);
		gaps[where] = gapsOf(column);
	};
	/** The settings open over a page, which is not what is to be measured then. */
	const page = () => (location.hash.startsWith("#/settings") ? document.querySelector("dialog .settings .section") : document.querySelector("[data-region=main] > div"));
	for (const hash of pages) {
		location.hash = `#/${hash}`;
		await wait(350);
		await until(page);
		look(hash, page());
		if (listed.includes(hash)) {
			const flip = document.querySelector<HTMLElement>('main [aria-label="목록으로 보기"], main [aria-label="카드로 보기"]');
			flip?.click();
			await wait(150);
			look(`${hash} (다른 모양)`, page());
		}
	}
	// The music of this device: every view of its tab, then the bar and the player of YouTube while a song plays.
	location.hash = "#/library";
	await wait(350);
	await until(() => document.querySelector("main [role=tab]"));
	[...document.querySelectorAll<HTMLElement>("main [role=tab]")].find(tab => tab.textContent?.trim() === "음악")?.click();
	await wait(350);
	for (const view of document.querySelectorAll<HTMLElement>("main [role=radiogroup] label")) {
		view.click();
		await wait(250);
		look(`library 음악 ${view.textContent?.trim()}`, page());
	}
	document.querySelector<HTMLElement>("main [role=radiogroup] label")?.click();
	await wait(250);
	document.querySelector<HTMLElement>('main [aria-label^="비 오는 밤"]')?.click();
	await wait(600);
	header("윗줄 음악 재생 중", findings);
	if (document.querySelector("[data-region=header] [data-music-control]")) findings.push({ where: "윗줄 음악 재생 중", what: "overflow", by: 1, detail: "음악 바가 윗줄에 있음" });
	/** A desktop has the player in its sidebar, a phone at the foot of the page. */
	const wide = !!document.querySelector("aside[data-region=nav] nav");
	const inside = (where: string, player: HTMLElement | null) => {
		if (!player) return void findings.push({ where, what: "missing", by: 0, detail: "" });
		const b = player.getBoundingClientRect();
		if (b.left < 0 || b.right > window.innerWidth + 1 || b.bottom > window.innerHeight + 1) findings.push({ where, what: "overflow", by: Math.round(Math.max(-b.left, b.right - window.innerWidth, b.bottom - window.innerHeight)), detail: "" });
		if (player.scrollWidth > player.clientWidth + 1) findings.push({ where, what: "overflow", by: Math.round(player.scrollWidth - player.clientWidth), detail: "" });
	};
	inside(wide ? "사이드바 카세트" : "하단 음악 바", document.querySelector(wide ? "aside [data-music-control]" : "main .music-bar [data-music-control]"));
	if (wide && document.querySelector("main [data-music-control]")) findings.push({ where: "사이드바 카세트", what: "overflow", by: 1, detail: "본문에도 음악 바가 있음" });
	const dock = document.querySelector("[data-music-control].dock");
	if (!dock) findings.push({ where: "YouTube 도크", what: "missing", by: 0, detail: "" });
	else {
		const box = dock.querySelector(".screen")!.getBoundingClientRect();
		if (box.width < 200 || box.height < 200) findings.push({ where: "YouTube 도크", what: "small", by: Math.round(Math.min(box.width, box.height)), detail: "" });
		if (box.width > 201 || box.height > 201) findings.push({ where: "YouTube 도크", what: "overflow", by: Math.round(Math.max(box.width - 200, box.height - 200)), detail: `${Math.round(box.width)}x${Math.round(box.height)}` });
		const all = dock.getBoundingClientRect();
		if (all.left < 0 || all.top < 0 || all.right > window.innerWidth || all.bottom > window.innerHeight) findings.push({ where: "YouTube 도크", what: "overflow", by: Math.round(Math.max(-all.left, -all.top, all.right - window.innerWidth, all.bottom - window.innerHeight)), detail: "" });
	}
	location.hash = "#/story/story-root";
	await wait(800);
	await until(() => document.querySelector("main [data-region=composer]") && document.querySelector("aside [role=tab]"));
	header("윗줄 이야기", findings);
	if (document.querySelector("[data-region=header] [data-music-control]")) findings.push({ where: "윗줄 이야기", what: "overflow", by: 1, detail: "음악 바가 윗줄에 있음" });
	const storyBar = document.querySelector<HTMLElement>("main .below [data-music-control]");
	const composer = document.querySelector<HTMLElement>("main [data-region=composer]");
	if (wide) inside("이야기의 사이드바 카세트", document.querySelector("aside [data-music-control]"));
	else if (!storyBar || !composer) findings.push({ where: "이야기 음악 바", what: "missing", by: 0, detail: "" });
	else {
		const sb = storyBar.getBoundingClientRect();
		const cb = composer.getBoundingClientRect();
		if (Math.abs(sb.left - cb.left) > 1.6) findings.push({ where: "이야기 음악 바", what: "left", by: Math.round((sb.left - cb.left) * 10) / 10, detail: "composer" });
		if (Math.abs(sb.right - cb.right) > 1.6) findings.push({ where: "이야기 음악 바", what: "right", by: Math.round((sb.right - cb.right) * 10) / 10, detail: "composer" });
		if (sb.bottom > cb.top + 1) findings.push({ where: "이야기 음악 바", what: "overflow", by: Math.round(sb.bottom - cb.top), detail: "composer 겹침" });
		if (storyBar.scrollWidth > storyBar.clientWidth + 1) findings.push({ where: "이야기 음악 바", what: "overflow", by: Math.round(storyBar.scrollWidth - storyBar.clientWidth), detail: "bar" });
	}
	for (const tab of document.querySelectorAll<HTMLElement>("aside [role=tab]")) {
		const label = tab.getAttribute("aria-label")!;
		tab.click();
		await wait(400);
		if (label !== "폰") look(`패널 ${label}`, document.querySelector("aside [role=tabpanel] > *"));
	}
	document.querySelector<HTMLElement>("aside [role=tab]")?.click();
	await wait(400);
	const show = async (name: string) => {
		// On a phone the panel went away after the last choice.
		if (!document.querySelector("aside")) {
			document.querySelector<HTMLElement>("[data-region=header] button:last-of-type")?.click();
			await wait(500);
		}
		document.querySelector<HTMLElement>('aside [aria-label^="보기: "]')?.click();
		await wait(200);
		[...document.querySelectorAll<HTMLElement>("[role=option]")].find(option => option.textContent?.trim() === name)?.click();
	};
	for (const name of ["비주얼 노벨", "라이브 스테이지"]) {
		await show(name);
		await until(() => document.querySelector("[data-part=game]"));
		await wait(500);
		header(`윗줄 ${name}`, findings);
		const stage = document.querySelector<HTMLElement>("[data-part=game]");
		if (!stage) findings.push({ where: name, what: "missing", by: 0, detail: "" });
		else if (stage.scrollWidth > stage.clientWidth + 1) findings.push({ where: name, what: "overflow", by: stage.scrollWidth - stage.clientWidth, detail: "" });
	}
	await show("스토리");
	await until(() => document.querySelector("main .messages"));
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
