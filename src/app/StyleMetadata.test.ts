import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import App from "./App.svelte";
import { sampleNaiPng, samplePrompt } from "./naiMetadata.fixture";

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it("그림 메타데이터와 Vibe 이미지를 별개로 보관하며 생성에는 전송하지 않는다", async () => {
	localStorage.clear();
	history.replaceState(null, "", "#/settings/chat");
	const transport = createMockTransport();
	const { media } = await transport.commands.appSettingsGetV1();
	await transport.commands.appSettingsSetV1({ media: { ...media, imageStyle: "my style", imageNegative: "my negative" } });
	const draw = vi.spyOn(transport.commands, "imageGenerateV1");
	const put = vi.spyOn(transport.commands, "blobPutV1");
	const shown = render(App, { transport });
	await fireEvent.click(await screen.findByRole("button", { name: "그림체 관리" }));
	await fireEvent.click(await screen.findByRole("button", { name: "새 그림체" }));
	const advanced = (await screen.findByText("고급 설정 · NovelAI")).closest("details")!;
	if (!advanced.open) await fireEvent.click(advanced.querySelector("summary")!);
	const choose = (file: File) => vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
		Object.defineProperty(this, "files", { value: [file] });
		this.dispatchEvent(new Event("change"));
	});
	choose(new File([sampleNaiPng().buffer], "sample.png", { type: "image/png" }));
	await fireEvent.click(await screen.findByRole("button", { name: "NAI 메타데이터 읽기" }));
	expect(await screen.findByText(samplePrompt, { normalizer: value => value })).toBeInTheDocument();
	expect(screen.queryByText("not intended to be saved")).toBeNull();
	expect(put).not.toHaveBeenCalled();
	const kept = async () => (await transport.commands.libraryListV1("document", false)).find(i => i.dataJson.includes('"imageStyle"'))!;
	await waitFor(async () => expect(JSON.parse((await kept()).dataJson).imageStyle.metadata).toContainEqual({ key: "prompt", text: samplePrompt }));
	expect(screen.getByRole("textbox", { name: "그림체" })).toHaveValue("my style");
	expect((await transport.commands.appSettingsGetV1()).media.imageStyle).toBe("my style");
	expect((await transport.commands.appSettingsGetV1()).media.imageNegative).toBe("my negative");

	URL.createObjectURL ??= () => "blob:picture";
	vi.stubGlobal("createImageBitmap", async () => ({ width: 1, height: 1, close: () => {} }));
	vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: () => {} } as never);
	vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(done => done(new Blob(["vibe"], { type: "image/webp" })));
	choose(new File(["synthetic vibe"], "vibe.png", { type: "image/png" }));
	await fireEvent.click(screen.getByRole("button", { name: "Vibe 이미지 등록" }));
	await waitFor(async () => expect(JSON.parse((await kept()).dataJson).imageStyle.vibePicture).toMatch(/^[a-f0-9]{64}$/));
	expect(put).toHaveBeenCalledTimes(1);
	expect(draw).not.toHaveBeenCalled();
	expect(JSON.parse((await kept()).dataJson).imageStyle.pictures).toEqual([]);
	const item = await kept();
	shown.unmount();
	history.replaceState(null, "", "#/settings/styles/" + item.id);
	render(App, { transport });
	expect(await screen.findByText(samplePrompt, { normalizer: value => value })).toBeInTheDocument();
	expect(await screen.findByRole("button", { name: "Vibe 이미지 변경" })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole("button", { name: "Vibe 이미지 삭제" }));
	await waitFor(async () => expect(JSON.parse((await kept()).dataJson).imageStyle.vibePicture).toBeUndefined());
	expect(JSON.parse((await kept()).dataJson).imageStyle.metadata).toContainEqual({ key: "prompt", text: samplePrompt });
	expect(draw).not.toHaveBeenCalled();
});