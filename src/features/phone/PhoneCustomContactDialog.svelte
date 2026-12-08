<script lang="ts">
	// 대화방 폰의 커스텀 연락처 만들기·고치기: 이름·소개(AI가 이 사람을 연기할 때 쓰는 설명)·상태 메시지·그림
	import { _ } from "svelte-i18n";
	import { ImagePlus, X } from "@lucide/svelte";
	import { Avatar, Button, Dialog, Field, IconButton, Input, Textarea } from "$shared/ui";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { chatPhone, type PhoneCustomContact } from "./chatPhone.svelte";

	let { hostId, contact, onclose }: { hostId: string; contact: PhoneCustomContact | null; onclose: () => void } = $props();

	let open = $state(true);
	// svelte-ignore state_referenced_locally (열 때의 값으로 시작)
	let name = $state(contact?.name ?? "");
	// svelte-ignore state_referenced_locally
	let description = $state(contact?.description ?? "");
	// svelte-ignore state_referenced_locally
	let status = $state(contact?.status ?? "");
	// svelte-ignore state_referenced_locally
	let avatar = $state<string | null>(contact?.avatar ?? null);
	let saving = $state(false);

	async function pickAvatar() {
		const [p] = await pickFiles([IMAGE_FILES], false);
		if (p) avatar = p;
	}
	async function save() {
		if (!name.trim() || saving) return;
		saving = true;
		try {
			await chatPhone.saveCustom({ id: contact?.id ?? null, hostConversationId: hostId, name, description, status, avatar, avatarFit: contact?.avatarFit ?? null, color: contact?.color ?? null });
			open = false;
			onclose();
		} finally {
			saving = false;
		}
	}
</script>

<Dialog bind:open title={contact ? $_("chatPhone.editContact") : $_("chatPhone.newContact")} {onclose}>
	<div class="form">
		<div class="avatar">
			<Avatar name={name || "?"} src={fileSrc(avatar)} size={64} />
			<IconButton label={$_("chatPhone.pickAvatar")} size="sm" onclick={pickAvatar}><ImagePlus /></IconButton>
			{#if avatar}<IconButton label={$_("chatPhone.clearAvatar")} size="sm" onclick={() => (avatar = null)}><X /></IconButton>{/if}
		</div>
		<Field label={$_("chatPhone.nameLabel")}><Input bind:value={name} maxlength={60} /></Field>
		<Field label={$_("chatPhone.descriptionLabel")} hint={$_("chatPhone.descriptionHint")}><Textarea bind:value={description} rows={6} /></Field>
		<Field label={$_("chatPhone.statusLabel")}><Input bind:value={status} maxlength={60} /></Field>
	</div>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => ((open = false), onclose())}>{$_("common.cancel")}</Button>
		<Button variant="primary" disabled={!name.trim() || saving} onclick={save}>{$_("common.save")}</Button>
	{/snippet}
</Dialog>

<style>
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.avatar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
</style>
