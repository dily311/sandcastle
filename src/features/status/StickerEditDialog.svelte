<script lang="ts">
	// 상태창 스티커 모양 바꾸기 (사용자 요청): 이모지를 쓰거나, 앱 그림에서 고르거나, 파일을 올린다 (올린 그림은 갤러리로 복사)
	import { Images, RotateCcw, Upload } from "@lucide/svelte";
	import { _ } from "$lib/utils/i18n";
	import { Button, Dialog, Field, Input } from "$shared/ui";
	import ImageLibraryDialog from "$shared/ui/ImageLibraryDialog.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import StickerFace from "./StickerFace.svelte";
	import { cleanEmoji, type StickerLook } from "./sticker";
	import { statusView } from "./statusView.svelte";
	import { untrack } from "svelte";

	interface Props {
		open: boolean;
		/** stickerId */
		id: string;
		/** 어느 상태창인지 (제목에) */
		label: string;
		onclose: () => void;
	}
	let { open, id, label, onclose }: Props = $props();

	let draft = $state<StickerLook | null>(null);
	let emoji = $state("");
	let library = $state(false);
	let uploading = $state(false);
	$effect(() => {
		if (!open) return;
		untrack(() => {
			draft = statusView.look(id);
			emoji = draft?.kind === "emoji" ? draft.text : "";
		});
	});

	function onEmoji() {
		const text = cleanEmoji(emoji);
		draft = text ? { kind: "emoji", text } : draft?.kind === "image" ? draft : null;
	}
	function usePath(path: string | null) {
		draft = path ? { kind: "image", path } : null;
		emoji = "";
	}
	async function upload() {
		const [p] = await pickFiles([IMAGE_FILES], false);
		if (!p) return;
		uploading = true;
		try {
			const [img] = await call(commands.importGalleryImages([p]), { source: "status" });
			if (img) usePath(img.path);
			library = false;
		} finally {
			uploading = false;
		}
	}
	function reset() {
		draft = null;
		emoji = "";
	}
	function save() {
		statusView.setLook(id, draft);
		onclose();
	}
</script>

<Dialog {open} title={$_("statusUi.stickerEditTitle", { values: { name: label } })} size="sm" {onclose}>
	<div class="edit">
		<div class="preview"><StickerFace look={draft} size={88} /></div>
		<Field label={$_("statusUi.stickerEmoji")} hint={$_("statusUi.stickerEmojiHint")}>
			<Input bind:value={emoji} maxlength={32} placeholder="🐰" oninput={onEmoji} />
		</Field>
		<div class="btns">
			<Button size="sm" variant="secondary" onclick={() => (library = true)}>{#snippet icon()}<Images />{/snippet}{$_("statusUi.stickerFromApp")}</Button>
			<Button size="sm" variant="secondary" loading={uploading} onclick={upload}>{#snippet icon()}<Upload />{/snippet}{$_("statusUi.stickerUpload")}</Button>
		</div>
	</div>
	{#snippet footer()}
		<Button variant="ghost" disabled={!draft} onclick={reset}>{#snippet icon()}<RotateCcw />{/snippet}{$_("statusUi.stickerReset")}</Button>
		<span class="grow"></span>
		<Button variant="ghost" onclick={onclose}>{$_("common.cancel")}</Button>
		<Button variant="primary" onclick={save}>{$_("common.save")}</Button>
	{/snippet}
</Dialog>

<ImageLibraryDialog
	open={library}
	value={draft?.kind === "image" ? draft.path : null}
	title={$_("statusUi.stickerFromApp")}
	onupload={upload}
	onpick={(p) => {
		usePath(p);
		library = false;
	}}
	onclose={() => (library = false)}
/>

<style>
	.edit {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.preview {
		display: grid;
		place-items: center;
		padding: var(--space-3);
		border-radius: var(--radius-md);
		background: var(--surface-2);
	}
	.btns {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.grow {
		flex: 1;
	}
</style>
