<script lang="ts">
	import { untrack } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { choosePicture } from "./choosing.svelte";
	import { assetsOf, cardText, introOf, parse, withCard } from "./people";
	import { useApp } from "./state.svelte";

	/** Changes a persona, or makes one when there is none. Nothing is kept until it is saved. */
	let { person, onsaved, onclose }: { person?: Person; onsaved?: (id: string) => void; onclose: () => void } = $props();
	const app = useApp();
	const before = untrack(() => ({
		name: person?.name ?? "",
		intro: person ? introOf(person) : "",
		about: person ? cardText(person, "description") : "",
		avatar: person ? assetsOf(person).avatar : null,
		main: !!person && app.persona?.id === person.id,
	}));
	const draft = $state({ ...before });
	const changed = $derived((Object.keys(before) as (keyof typeof before)[]).some(key => draft[key] !== before[key]));
	const face = $derived<Person | null>(draft.avatar || person ? { ...(person ?? ({ id: "" } as Person)), name: draft.name, metaJson: JSON.stringify({ assets: { avatarBlobSha256: draft.avatar } }) } : null);
	let busy = $state(false);

	async function pickPicture() {
		draft.avatar = (await choosePicture(draft.avatar)) ?? draft.avatar;
	}
	async function save(e: SubmitEvent) {
		e.preventDefault();
		const name = draft.name.trim();
		if (!name || busy) return;
		busy = true;
		const kept = person ?? (await app.createPerson("persona", name));
		if (!kept) {
			busy = false;
			return;
		}
		await app.savePerson(kept.id, { name, cardJson: withCard(kept, { description: draft.about }), metaJson: JSON.stringify({ ...parse(kept.metaJson), creator_notes: draft.intro.trim() || undefined }) });
		if (draft.avatar && draft.avatar !== before.avatar) await app.setAvatar(kept.id, draft.avatar);
		if (draft.main && !before.main) await app.change({ defaultPersonaId: kept.id });
		onsaved?.(kept.id);
		onclose();
	}
</script>

<Dialog title={t(person ? "story.persona" : "people.newPersona")} keep={changed} {onclose}>
	<form onsubmit={save}>
		<div class="top">
			<button type="button" class="picture" aria-label={t("people.picture")} title={t("people.picture")} onclick={pickPicture}>
				{#if face}<Portrait person={face} />{:else}<Icon name="image" />{/if}
			</button>
			<div class="names">
				<TextField bare label={t("providers.name")} placeholder={t("providers.name")} maxlength={80} bind:value={draft.name} />
				<TextField bare label={t("persona.intro")} placeholder={t("persona.intro")} maxlength={120} bind:value={draft.intro} />
			</div>
		</div>
		<TextField bare rows={7} label={t("card.description")} placeholder={t("persona.aboutHint")} bind:value={draft.about} />
		<!-- There is always a default one, so it is given to another, not taken away. -->
		<div class="main"><span aria-hidden="true">{t("persona.main")}</span><Switch label={t("persona.main")} checked={draft.main} disabled={before.main} onchange={on => (draft.main = on)} /></div>
		<Button type="submit" look="primary" disabled={busy || !draft.name.trim()}>{t("common.save")}</Button>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.top {
		display: flex;
		gap: var(--space-3);
	}
	.picture {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: center;
		width: 6rem;
		height: 6rem;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--field);
		color: var(--text-secondary);
		font-size: 2.25rem;
	}
	.picture:hover {
		opacity: 0.88;
	}
	.names {
		display: flex;
		flex: 1;
		flex-direction: column;
		justify-content: space-between;
		min-width: 0;
		--control-height: 2.625rem;
	}
	.main {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--fs-secondary);
	}
	form > :global(button) {
		align-self: flex-end;
		min-width: 6.5rem;
	}
	@media (max-width: 900px) {
		form > :global(button) {
			align-self: stretch;
			min-height: 2.875rem;
		}
	}
</style>
