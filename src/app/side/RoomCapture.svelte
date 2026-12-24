<script lang="ts">
	import { tick } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import { saveFile } from "../files";

	/** Makes one picture of the marked messages. `list` shows only those while `shooting`. */
	let { list, count, anonymous = $bindable(), shooting = $bindable(), onclose }: { list: HTMLElement; count: number; anonymous: boolean; shooting: boolean; onclose: () => void } = $props();
	async function shoot(): Promise<Blob> {
		shooting = true;
		await tick();
		try {
			const { toBlob } = await import("html-to-image");
			let ground = "";
			for (let at: HTMLElement | null = list; at && !ground; at = at.parentElement) {
				const color = getComputedStyle(at).backgroundColor;
				if (color !== "transparent" && !/, 0\)$/.test(color)) ground = color;
			}
			// Putting the Korean font into the picture takes many seconds.
			const picture = await toBlob(list, { filter: node => !node.classList?.contains("away"), pixelRatio: 2, skipFonts: true, width: list.offsetWidth, height: list.scrollHeight, backgroundColor: ground || "white" });
			if (!picture) throw new Error("no picture");
			return picture;
		} finally {
			shooting = false;
		}
	}
	async function use(what: () => Promise<unknown>) {
		try {
			await what();
			onclose();
		} catch (error) {
			showError(t("capture.failed"), error);
		}
	}
	const save = () => use(async () => saveFile(`capture-${new Date().toISOString().slice(0, 19).replace(/[-:T]/g, "")}.png`, await shoot()));
	// The clipboard only listens right after the press, so it gets a promise of the picture.
	const copy = () => use(async () => (await navigator.clipboard.write([new ClipboardItem({ "image/png": shoot() })]), showInfo(t("entry.copied"))));
</script>

<div role="toolbar" aria-label={t("capture.title")}>
	<span role="status">{shooting ? t("capture.making") : count ? t("story.picked", { count: String(count) }) : t("capture.pick")}</span>
	<label><input type="checkbox" bind:checked={anonymous} />{t("capture.anonymous")}</label>
	<p>
		<Button look="text" onclick={onclose}>{t("common.cancel")}</Button>
		<Button disabled={!count || shooting} onclick={copy}>{t("entry.copy")}</Button>
		<Button look="primary" disabled={!count || shooting} onclick={save}>{t("common.save")}</Button>
	</p>
</div>

<style>
	div {
		display: flex;
		flex-shrink: 0;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-3) 0;
		font-size: var(--fs-secondary);
	}
	label,
	p {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	p {
		justify-content: flex-end;
		width: 100%;
	}
</style>
