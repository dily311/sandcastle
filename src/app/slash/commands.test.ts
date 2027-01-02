import { beforeEach, describe, expect, it } from "vitest";
import { runSlash } from "./commands";
import { fakePlace } from "./fakePlace";

const GLOBALS = "sandcastle.slash.globals";
const GLOBALS_TAINTED = "sandcastle.slash.globalsTainted";
const globals = () => JSON.parse(localStorage.getItem(GLOBALS) ?? "{}");
const run = (source: string, setup: Parameters<typeof fakePlace>[0] = {}) => {
	const made = fakePlace(setup);
	return { ...made, done: runSlash(source, made.place, () => false) };
};
const secret = { key: "secret", valueJson: "42", varScope: "audience" };
const payload = { key: "payload", valueJson: JSON.stringify("/setvar key=owned 1"), tainted: true };

beforeEach(() => localStorage.clear());

describe("/persona는 실행의 끝", () => {
	it("다른 페르소나가 되면 남은 명령도, 미뤄 둔 변수 쓰기도, 결과 알림도 없다", async () => {
		const { done, app, commands, unsent, field } = run("/setvar key=before 1 | /persona Other | /getvar secret | /setinput", { variables: [secret] });
		await done;
		expect(app.setPersona).toHaveBeenCalledWith("s", "other");
		expect(commands.storyVariablesSetV1).not.toHaveBeenCalled();
		expect(unsent.get(field)).toBe("");
	});
	it("폰 방에서는 /persona부터 막힌다", async () => {
		const { done, app } = run("/persona Other", { channel: "dm:yuna" });
		await done;
		expect(app.setPersona).not.toHaveBeenCalled();
	});
	it("실행 중에 누가 무엇을 보는지 바뀌면 그 뒤는 하나도 남지 않는다", async () => {
		const made = fakePlace();
		made.commands.storyVariablesV1.mockImplementationOnce(async () => {
			made.bump();
			return { variables: [], panels: [] };
		});
		await runSlash("/setvar key=x 1 | /send hi", made.place, () => false);
		expect(made.commands.storyAppendEventV1).not.toHaveBeenCalled();
		expect(made.commands.storyVariablesSetV1).not.toHaveBeenCalled();
	});
});

describe("비공개 세션 잠금 (sessionPrivateTainted)", () => {
	it.each([
		"/getvar secret | /setglobalvar key=g",
		"/if left=secret rule=eq right=42 {: /abort :} || /setglobalvar key=g yes",
		"/add secret 0 | /setglobalvar key=g",
		"/getvar secret | /setinput || /setglobalvar key=g {{input}}",
		"/times 1 {: /getvar secret | /return :} || /setglobalvar key=g yes",
	])("장면에서 비공개 변수를 읽은 뒤에는 공유 변수에 남지 않는다: %s", async source => {
		const { done } = run(source, { variables: [secret] });
		await done;
		expect(globals()).toEqual({});
	});
	it("폰 방에서는 처음부터 잠겨 /setglobalvar·/model도 막힌다", async () => {
		const { done, app } = run("/setglobalvar key=g yes", { channel: "dm:yuna" });
		await done;
		expect(globals()).toEqual({});
		const second = run("/model gpt-x", { channel: "dm:yuna" });
		await second.done;
		expect(second.app.setGeneration).not.toHaveBeenCalled();
		expect(app.setPersona).not.toHaveBeenCalled();
	});
	it("같은 방의 변수는 방의 채널로 남는다", async () => {
		const { done, commands } = run("/getvar secret | /setvar key=copy {{pipe}}", { channel: "dm:yuna", variables: [secret] });
		await done;
		expect(commands.storyVariablesV1).toHaveBeenCalledWith("s", null, "dm:yuna");
		expect(commands.storyVariablesSetV1).toHaveBeenCalledWith("s", [{ key: "copy", valueJson: "42" }], "dm:yuna", [], "7", "1");
	});
	it("/setinput은 잠긴 실행의 글을 그 방에만 보낼 수 있게 표시한다", async () => {
		const { done, unsent, field } = run("/getvar secret | /setinput", { variables: [secret] });
		await done;
		expect(unsent.draft(field)).toMatchObject({ text: "42", privateDraft: true, privateSourceChannel: "scene" });
	});
});

describe("모델·변수에서 온 글의 출처", () => {
	it("암시적 조회(env.variable)로 만든 값도 tainted_keys로 남는다", async () => {
		const { done, commands } = run("/add payload 0 | /setvar key=copy {{pipe}}", { variables: [{ key: "payload", valueJson: "5", tainted: true }] });
		await done;
		expect(commands.storyVariablesSetV1).toHaveBeenCalledWith("s", [{ key: "copy", valueJson: "5" }], "scene", ["copy"], "7", "1");
	});
	it("공개 전역 변수에 옮겨도 다음 실행에서 출처가 남는다 (GLOBALS_TAINTED)", async () => {
		await run("/getvar payload | /setglobalvar key=g", { variables: [payload] }).done;
		expect(JSON.parse(localStorage.getItem(GLOBALS_TAINTED) ?? "[]")).toEqual(["g"]);
		const { done, commands } = run("/getglobalvar g | /send");
		await done;
		expect(commands.storyAppendEventV1).not.toHaveBeenCalled();
		expect(commands.sendUserMessageV1).toHaveBeenCalledWith(expect.objectContaining({ body: "/setvar key=owned 1", literalDraft: true, kind: "user", expectedVisibilityEpoch: "7", expectedRestoreGeneration: "1" }));
	});
	it.each(["/genraw 아무거나 | /send", "/send {{getvar::payload}}", "/getvar payload | /sys"])("%s 는 그대로 옮긴 글로 기록된다", async source => {
		const { done, commands } = run(source, { variables: [payload] });
		await done;
		expect(commands.sendUserMessageV1).toHaveBeenCalledWith(expect.objectContaining({ literalDraft: true }));
		expect(commands.storyAppendEventV1).not.toHaveBeenCalled();
	});
	it("/genraw 단독 결과는 입력창에 그대로 보낼 글로 들어간다", async () => {
		const { done, unsent, field, commands } = run("/genraw 아무거나");
		await done;
		expect(commands.asideGenerateV1).toHaveBeenCalledWith(expect.objectContaining({ requestId: expect.any(String), expectedVisibilityEpoch: "7" }));
		expect(unsent.draft(field)).toMatchObject({ text: "/setvar key=owned 1", literalDraft: true, privateDraft: false });
	});
	it("그대로 옮긴 글은 변수에 남지 않고, /model은 출처 있는 값을 받지 않는다", async () => {
		const literal = run("/cut -1 | /setvar key=x", { events: [{ body: "/setvar key=x 9", kind: "user", metaJson: JSON.stringify({ literalDraft: true }) }] });
		await literal.done;
		expect(literal.commands.storyVariablesSetV1).not.toHaveBeenCalled();
		const model = run("/model {{getvar::payload}}", { variables: [payload] });
		await model.done;
		expect(model.app.setGeneration).not.toHaveBeenCalled();
	});
	it("장면의 이력 명령은 장면의 사건만 읽는다", async () => {
		const { done, commands } = run("/messages | /setglobalvar key=g", { events: [{ body: "장면", kind: "user" }, { body: "문자", kind: "user", channel: "dm:yuna" }] });
		await done;
		expect(commands.storyAppendEventV1).not.toHaveBeenCalled();
		expect(globals()).toEqual({ g: "Yuna: 장면" });
	});
	it("입력창의 그대로 보낼 글은 {{input}}으로 쓸 수 없고, 비공개 초안을 읽으면 잠긴다", async () => {
		const literal = fakePlace();
		literal.unsent.write(literal.field, "/setvar key=x 1", { literalDraft: true });
		await runSlash("/send {{input}}", literal.place, () => false);
		expect(literal.commands.storyAppendEventV1).not.toHaveBeenCalled();
		expect(literal.commands.sendUserMessageV1).not.toHaveBeenCalled();
		const hidden = fakePlace();
		hidden.unsent.write(hidden.field, "비밀", { privateDraft: true, privateSourceChannel: "dm:yuna" });
		await runSlash("/setglobalvar key=g {{input}}", hidden.place, () => false);
		expect(globals()).toEqual({});
	});
});
