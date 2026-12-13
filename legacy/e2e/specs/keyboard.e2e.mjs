// 키보드만으로 주요 흐름 (5-C-3-6, 정식 릴리스 기준 Q6 ①):
// 캐릭터 고르기 → 대화 보내기 → 다시 생성(스와이프로 새 응답) → 이전 응답 → 설정 바꾸기 → 폰 대화.
// 화면 조작은 키(Tab·Shift+Tab·Enter·Space·단축키)만 쓴다. 시험 데이터(캐릭터·가짜 공급자 연결)는 smoke와 같이 백엔드로 준비한다.
// 실행: pnpm e2e:build && pnpm e2e (smoke.e2e.mjs와 같은 준비)
import path from "node:path";
import { fileURLToPath } from "node:url";
import { browser, $, $$, expect } from "@wdio/globals";
import { startFakeOpenAI, REPLY } from "../fake-openai.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const card = path.join(root, "e2e", "fixtures", "e2e-character.json");

function invoke(cmd, args = {}) {
	return browser.executeAsync(
		(cmd, args, done) => {
			window.__TAURI_INTERNALS__.invoke(cmd, args).then(
				(v) => done({ ok: v }),
				(e) => done({ err: e }),
			);
		},
		cmd,
		args,
	);
}
async function must(cmd, args) {
	const r = await invoke(cmd, args);
	if (r.err) throw new Error(`${cmd} 실패: ${JSON.stringify(r.err)}`);
	return r.ok;
}

/** 지금 포커스가 sel에 맞고 (text가 있으면) 그 글을 담고 있는가 */
const focused = (sel, text) =>
	browser.execute(
		(sel, text) => {
			const el = document.activeElement;
			return !!el && el.matches(sel) && (!text || (el.textContent ?? "").includes(text) || (el.getAttribute("aria-label") ?? "").includes(text));
		},
		sel,
		text ?? "",
	);

/** 지금 포커스가 무엇인지 (실패 안내용) */
const describeFocus = () =>
	browser.execute(() => {
		const el = document.activeElement;
		if (!el || el === document.body) return "(body)";
		return `${el.tagName.toLowerCase()}${el.getAttribute("role") ? `[role=${el.getAttribute("role")}]` : ""} "${(el.getAttribute("aria-label") ?? el.textContent ?? "").trim().slice(0, 30)}"`;
	});

/** Tab(또는 Shift+Tab)만 눌러 sel에 포커스를 옮긴다. 못 닿으면 실패 — 키보드로 갈 수 없는 것 */
async function tabTo(sel, { text, max = 300, back = false } = {}) {
	const seen = [];
	for (let i = 0; i < max; i++) {
		if (await focused(sel, text)) return;
		await browser.keys(back ? ["Shift", "Tab"] : ["Tab"]);
		if (i % 10 === 0) seen.push(await describeFocus());
	}
	throw new Error(`키보드(Tab)로 ${sel}${text ? ` "${text}"` : ""}에 닿지 못함. 지나간 곳(10번마다): ${seen.slice(-12).join(" → ")}`);
}

const shortcut = (...keys) => browser.keys(["Control", ...keys]);
/** 단축키로 연 화면이 정말 열렸는지 */
const onPage = (page) =>
	browser.waitUntil(() => browser.execute((p) => document.querySelector(".app")?.dataset.page === p, page), {
		timeout: 10_000,
		timeoutMsg: `${page} 화면이 열리지 않음 (단축키)`,
	});
const replies = () => $$(`//div[contains(normalize-space(.), "${REPLY}")]`);

describe("키보드만으로 (Q6)", () => {
	let fake;
	let profileId;
	let characterId;

	before(async () => {
		fake = await startFakeOpenAI();
		await browser.waitUntil(
			() =>
				browser.execute(() => {
					try {
						localStorage.setItem("sc.locale", "ko");
						return true;
					} catch {
						return false;
					}
				}),
			{ timeout: 30_000, interval: 500, timeoutMsg: "앱 화면이 뜨지 않음" },
		);
		// 백엔드 설정의 언어도 맞춘다: localStorage만 바꾸면 뒤의 설정 변경 이벤트(app_setting::changed)가 옛 언어(러너의 en)를 실어 와 화면을 영어로 되돌린다
		await must("update_app_setting", { patch: { language: "ko" } });
		// 준비: 캐릭터·가짜 공급자 연결·폰 기능 (화면 조작이 아니라 시험 데이터)
		const imported = await must("import_sillytavern", { path: card, name: null, characterId: null, presetId: null });
		characterId = imported.character?.id;
		const p = await must("create_api_profile", {
			input: { name: "E2E 키보드", provider: "openai", formatType: "openai", baseUrl: fake.url, model: "fake-model" },
			apiKey: "sk-e2e-keyboard",
		});
		profileId = p.id;
		await must("update_app_setting", { patch: { selectedApiProfile: p.id, sendOnEnter: true } });
		await must("update_feature_setting", { id: "phone", enabled: true });
		// 앱은 마지막 화면을 기억한다(없으면 홈) — 캐릭터 화면에서 시작하게 넣어 둔다. 홈에서 시작하면 첫 Ctrl+2가 시작 화면 정하기와 겹친다
		await browser.execute(() => localStorage.setItem("sandcastle.lastRoute", JSON.stringify({ page: "character" })));
		await browser.refresh();
		await onPage("character");
	});
	after(async () => {
		// 앱은 마지막 화면을 기억한다 — 다음 스펙(smoke)이 캐릭터 화면에서 시작하게 돌려 둔다
		await shortcut("2").catch(() => {});
		await onPage("character").catch(() => {});
		await browser.execute(() => localStorage.setItem("sandcastle.lastRoute", JSON.stringify({ page: "character" }))).catch(() => {});
		if (profileId) await invoke("delete_api_profile", { id: profileId });
		// 가져온 캐릭터(와 대화)를 치워 다음 스펙(smoke)이 새 캐릭터에서 시작하게
		if (characterId) await invoke("delete_character", { id: characterId });
		await invoke("update_feature_setting", { id: "phone", enabled: false });
		await fake?.close();
	});

	it("캐릭터를 고르고 대화를 보낸다", async () => {
		await shortcut("2"); // 캐릭터 화면 (Ctrl+2)
		await onPage("character");
		await tabTo("[role='button'][aria-label='Pebble']");
		await browser.keys(["Enter"]);
		await tabTo("button", { text: "대화 시작" });
		await browser.keys(["Enter"]);
		await tabTo("textarea[aria-label='메시지']");
		await browser.keys("키보드로 보내는 메시지".split(""));
		await browser.keys(["Enter"]); // 보내기 (Enter로 보내기 설정)
		await browser.waitUntil(async () => (await replies()).length > 0, { timeout: 30_000, timeoutMsg: "응답이 오지 않음" });
	});

	it("다시 생성(새 스와이프)하고 이전 응답으로 돌아간다", async () => {
		await tabTo("button[aria-label='새 응답 만들기 (스와이프)']", { back: true });
		await browser.keys(["Enter"]);
		await browser.waitUntil(async () => (await $("//span[contains(., '2 / 2')]").isExisting()), { timeout: 30_000, timeoutMsg: "새 응답이 생기지 않음" });
		await tabTo("button[aria-label='이전 응답']", { back: true });
		await browser.keys(["Enter"]);
		await expect($("//span[contains(., '1 / 2')]")).toBeExisting({ wait: 10_000 });
	});

	it("설정을 키보드로 바꾼다", async () => {
		await shortcut(","); // 설정 (Ctrl+,)
		await onPage("settings");
		// 좁은 창에서는 설정 목록만 보이므로 항목을 골라 들어간다 (넓은 창에서도 같은 길)
		await tabTo("button", { text: "기본 설정" });
		await browser.keys(["Enter"]);
		await tabTo("[role='switch']");
		const before = await browser.execute(() => document.activeElement?.getAttribute("aria-checked"));
		await browser.keys([" "]);
		await browser.waitUntil(async () => (await browser.execute(() => document.activeElement?.getAttribute("aria-checked"))) !== before, {
			timeout: 5_000,
			timeoutMsg: "스위치가 바뀌지 않음",
		});
		await browser.keys([" "]); // 되돌림
	});

	it("폰 대화를 키보드로 보낸다", async () => {
		await shortcut("3"); // 폰 (Ctrl+3)
		await onPage("phone");
		await tabTo("button[aria-label='메시지']");
		await browser.keys(["Enter"]);
		// 메신저는 친구 탭으로 열린다 — 채팅 탭으로 옮겨야 "새 채팅"이 있다
		await tabTo("button", { text: "채팅" });
		await browser.keys(["Enter"]);
		await tabTo("button[aria-label='채팅방 추가']");
		await browser.keys(["Enter"]);
		// 채팅방 추가 창: 나(기본 선택) + Pebble 한 사람을 골라 1:1 대화를 연다
		await tabTo("[role='checkbox']", { text: "Pebble" });
		await browser.keys([" "]);
		await tabTo("button", { text: "대화하기" });
		await browser.keys(["Enter"]);
		await tabTo("textarea");
		await browser.keys("폰에서 보내는 메시지".split(""));
		await browser.keys(["Enter"]);
		// 폰 답장은 엔진이 상대의 바쁨·수다스러움에 따라 늦게 보낸다(답장 반응은 늘 켜짐) — 키보드로 보내 저장됐는지까지만 본다
		await browser.waitUntil(async () => (await $$(`//div[contains(@class, 'sc-bubble') and contains(., '폰에서 보내는 메시지')]`)).length > 0, {
			timeout: 30_000,
			timeoutMsg: "보낸 폰 메시지가 보이지 않음",
		});
		await browser.waitUntil(async () => (await browser.execute(() => document.querySelector("textarea")?.value ?? "")) === "", {
			timeout: 5_000,
			timeoutMsg: "입력칸이 비지 않음",
		});
	});
});
