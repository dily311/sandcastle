<script lang="ts">
	import { drop } from "$/app/drop";
	import { untrack } from "svelte";
	import type { PhoneOwnerV1 as Owner, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t, type TextKey } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { pick } from "../files";
	import { assetsOf, isDaily, phoneBubbles, phoneFills, phoneHues, phoneIcons } from "../people";
	import { byName } from "../listing.svelte";
	import { useApp } from "../state.svelte";
	import ContactsDialog from "./ContactsDialog.svelte";
	import PhoneRooms from "./PhoneRooms.svelte";

	/** The settings app of the phone. `owner` is the persona whose talks are shown. */
	let { story, owner = $bindable() }: { story: Story; owner: string | null } = $props();
	const app = useApp();
	const daily = $derived(isDaily(story));
	const persona = $derived(app.person(story.personaId)!);
	const look = $derived(app.phoneLook(persona.id));
	const contacts = $derived(app.contactsOf(story.id).flatMap(id => app.person(id) ?? []).toSorted((a, b) => byName(a.name, b.name)));
	let adding = $state(false);
	let owners = $state.raw<Owner[]>([]);
	const chosen = $derived(owners.find(o => o.personaId === owner));

	$effect(() => {
		void app.changes;
		if (daily) untrack(() => void load());
	});
	async function load() {
		try {
			owners = await app.commands.phoneOwnersV1();
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	async function hang(where: "wall" | "room", given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		const sha = file && (await app.savePicture(file));
		if (sha) await app.changePhoneLook(persona.id, { [where]: sha });
	}
	const size = (bytes: string) => t("phoneSettings.megabytes", { size: (Number(bytes) / 1e6).toLocaleString(language(), { maximumFractionDigits: 1 }) });
</script>

{#if chosen}
	<PhoneRooms owner={chosen} />
{:else}
	<div class="settings">
		{#if daily}
			<section aria-label={t("phone.contacts")}>
				<div class="line"><b>{t("phone.contacts")}</b><IconButton icon="plus" label={t("contacts.add")} onclick={() => (adding = true)} /></div>
				<ul>
					{#each contacts as person (person.id)}
						<li><Face {person} size="1.75rem" /><span>{person.name}</span><IconButton icon="close" label={t("contacts.remove", { name: person.name })} onclick={() => app.removeContact(story.id, person.id)} /></li>
					{:else}<li><small>{t("contacts.none")}</small></li>{/each}
				</ul>
				<small>{t("contacts.removeHelp")}</small>
			</section>
		{/if}
		<section aria-label={t("phoneSettings.walls")}>
			<b>{t("phoneSettings.walls")}</b>
			<div class="walls">
				{#each ["wall", "room"] as const as where (where)}
					{@const sha = look[where] ?? (where === "wall" ? assetsOf(persona).background : null)}
					<div>
						<button type="button" class="paper" aria-label={t(`phoneSettings.${where}`)} onclick={() => hang(where)} {@attach drop("image/*", files => hang(where, files), { one: true })}>{#if sha}<Picture sha256={sha} />{:else}<Icon name="image" />{/if}</button>
						<span>{t(`phoneSettings.${where}`)}</span>
						{#if look[where]}<Button onclick={() => app.changePhoneLook(persona.id, { [where]: null })}>{t("look.normal")}</Button>{/if}
					</div>
				{/each}
			</div>
		</section>
		<section aria-label={t("phoneSettings.design")}>
			<b>{t("phoneSettings.design")}</b>
			<RadioGroup label={t("phoneSettings.mode")} value={look.mode ?? "app"} options={(["app", "light", "dark"] as const).map(value => ({ value, label: t(`phoneSettings.mode.${value}`) }))} onchange={mode => app.changePhoneLook(persona.id, { mode: mode === "app" ? null : mode })} />
			<RadioGroup label={t("phoneSettings.icons")} value={look.icons} options={phoneIcons.map(value => ({ value, label: t(`phoneSettings.icons.${value}`) }))} onchange={icons => app.changePhoneLook(persona.id, { icons })} />
			<RadioGroup label={t("phoneSettings.bubbles")} value={look.bubbles} options={phoneBubbles.map(value => ({ value, label: t(`phoneSettings.bubbles.${value}`) }))} onchange={bubbles => app.changePhoneLook(persona.id, { bubbles })} />
			<div class="line"><span>{t("phoneSettings.fill")}</span><Select label={t("phoneSettings.fill")} value={look.fill} options={phoneFills.map(value => ({ value, label: t(`phoneSettings.fill.${value}`) }))} onchange={fill => app.changePhoneLook(persona.id, { fill })} /></div>
			<div class="line"><span>{t("phoneSettings.tail")}</span><Switch label={t("phoneSettings.tail")} checked={look.tail} onchange={tail => app.changePhoneLook(persona.id, { tail })} /></div>
			<div class="colors" role="group" aria-label={t("phoneSettings.color")}>
				<button type="button" aria-pressed={!look.color} aria-label={t("look.normal")} onclick={() => app.changePhoneLook(persona.id, { color: null })}><Icon name="close" small /></button>
				{#each phoneHues as hue (hue)}<button type="button" style:background="var(--color-{hue}-soft)" aria-pressed={look.color === hue} aria-label={t(`theme.${hue}` as TextKey)} onclick={() => app.changePhoneLook(persona.id, { color: hue })}></button>{/each}
				<label title={t("phoneSettings.own")}><input type="color" aria-label={t("phoneSettings.own")} value={look.color?.startsWith("#") ? look.color : "#888888"} onchange={e => app.changePhoneLook(persona.id, { color: e.currentTarget.value })} /></label>
			</div>
		</section>
		{#if daily}
			<section aria-label={t("phoneSettings.owners")}>
				<b>{t("phoneSettings.owners")}</b>
				<ul>
					{#each owners as one (one.personaId)}
						{@const person = app.person(one.personaId)}
						{#if person}
							<li>
								<button type="button" class="owner" disabled={!one.storyId} onclick={() => (owner = one.personaId)}>
									<Face {person} size="1.75rem" />
									<span>{person.name}<small>{one.storyId ? t("phoneSettings.holds", { contacts: one.contacts.toLocaleString(), rooms: one.rooms.toLocaleString(), messages: one.messages.toLocaleString(), size: size(one.pictureBytes) }) : t("phoneSettings.unopened")}</small></span>
								</button>
								{#if one.personaId === persona.id}<small>{t("phoneSettings.current")}</small>{:else}<Button onclick={() => app.holdPhone(one.personaId)}>{t("phoneSettings.switch")}</Button>{/if}
							</li>
						{/if}
					{/each}
				</ul>
			</section>
		{/if}
	</div>
{/if}

{#if adding}<ContactsDialog {story} onclose={() => (adding = false)} />{/if}

<style>
	.settings {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-20);
		min-height: 0;
		padding-bottom: var(--space-16);
		overflow-y: auto;
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		font: var(--text-body);
	}
	.line,
	li {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	.line b,
	li > span,
	.owner > span {
		flex: 1;
		min-width: 0;
	}
	ul {
		display: flex;
		flex-direction: column;
		max-height: 18rem;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	li {
		flex-shrink: 0;
		min-height: 2.75rem;
	}
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.owner {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		padding: var(--space-8);
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		text-align: left;
	}
	.owner:hover:enabled {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.owner span {
		display: flex;
		flex-direction: column;
	}
	.walls {
		display: flex;
		gap: var(--space-16);
	}
	.walls > div {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-4);
		width: 6rem;
		font: var(--text-caption);
	}
	.paper {
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 9 / 16;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.paper :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.colors {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(2.5rem, 1fr));
		gap: var(--space-8);
	}
	.colors button,
	.colors label,
	.colors input {
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 1;
		padding: 0;
		border: 0;
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		border-radius: var(--radius-control);
	}
	.colors input {
		cursor: pointer;
	}
	.colors [aria-pressed="true"] {
		outline: var(--stroke-thick) solid var(--color-text);
		outline-offset: -2px;
	}
</style>
