<script lang="ts">
	import type { BlobRecordV1 as Kept, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import { attachmentsOf } from "$/pages/story/timeline.svelte";
	import ImagePicker from "$/ui/ImagePicker.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { moment } from "$/ui/time";
	import type { Shown } from "$/ui/viewing.svelte";
	import { choosing } from "./choosing.svelte";
	import { everything } from "./exporting";
	import { pick } from "./files";
	import { ILLUSTRATION, parse } from "./people";
	import { nameOf, usesOf } from "./pictureUses";
	import { useApp } from "./state.svelte";

	/** Fills the picture picker with what the app has. `story` is the one on screen. */
	let { story }: { story: Story | undefined } = $props();
	const app = useApp();
	const wish = $derived(choosing()!);
	let kept = $state.raw<Kept[] | null>(null);
	let here = $state.raw<Shown[]>([]);
	let busy = $state(false);

	$effect(() => {
		Promise.all([app.commands.blobListImagesV1(), app.library.load()]).then(
			([found]) => (kept = found.toSorted((a, b) => Number(b.createdAt) - Number(a.createdAt))),
			error => showError(t("error.load"), error),
		);
	});
	$effect(() => {
		if (!story) return;
		const { id } = story;
		everything(app.commands, id).then(
			events => {
				const found = new Map<string, Shown>();
				for (const e of events.filter(e => app.sees(id, e)).toReversed()) {
					const drawn = e.kind === ILLUSTRATION ? parse(e.metaJson).blobSha256 : null;
					for (const sha256 of typeof drawn === "string" ? [drawn] : attachmentsOf(e)) if (!found.has(sha256)) found.set(sha256, { sha256, name: moment(Number(e.atMs), language()) });
				}
				here = [...found.values()];
			},
			error => showError(t("error.load"), error),
		);
	});
	$effect(() => () => choosing()?.answer([]));
	const uses = $derived(usesOf(app));
	const saved = $derived(kept?.map(k => ({ sha256: k.sha256, name: nameOf(uses, k) })) ?? null);
	const assets = $derived([...uses].map(([sha256, of]) => ({ sha256, name: [...new Set(of.map(u => u.name))].join(", ") })));

	async function upload() {
		const { files, many, answer } = wish;
		const picked = await pick(files?.accept ?? "image/*", many || files !== null);
		if (!picked.length) return;
		if (files) {
			answer([]);
			return files.take(picked);
		}
		busy = true;
		const pictures: Shown[] = [];
		for (const file of picked) {
			const sha256 = await app.savePicture(file);
			if (sha256) pictures.push({ sha256, name: file.name });
		}
		busy = false;
		if (pictures.length) answer(pictures);
	}
</script>

<ImagePicker {saved} {assets} here={story && here} current={wish.current} {busy} onpick={picture => wish.answer([picture])} onupload={upload} onclose={() => choosing()?.answer([])} />
