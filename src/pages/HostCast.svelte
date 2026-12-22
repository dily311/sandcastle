<script lang="ts">
	import { untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { HostMemberV1_Serialize as Member, LoreOriginalV1 as Original, PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { byName } from "$/app/listing.svelte";
	import { parse } from "$/app/people";
	import { entryIdsOf, loreOf } from "$/app/side/lore";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Menu from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";

	/** The people who live in a card. With them the card is a world, and they are who one meets there. */
	let { host }: { host: Person } = $props();
	const app = useApp();
	const { commands } = app;
	let cast = $state.raw<Member[]>([]);
	let asking = $state<"new" | "copy" | "lore" | null>(null);
	const picked = new SvelteSet<string>();
	let bookId = $state("");
	let original = $state<Original>("disable");
	const others = $derived(app.people.filter(p => p.kind === "character" && p.id !== host.id && !app.hostCastOf(p.id).length).toSorted((a, b) => byName(a.name, b.name)));
	const books = $derived(app.library.all("lorebook").filter(b => b.scope !== "story"));
	const book = $derived(books.find(b => b.id === bookId) ?? books.find(b => b.scopeId === host.id) ?? books[0]);
	const entries = $derived.by(() => {
		if (!book) return [];
		const ids = entryIdsOf(book);
		return loreOf(book).map((lore, i) => ({ id: ids[i], name: lore.name || lore.keys[0] || "", enabled: lore.enabled }));
	});

	$effect(() => {
		void app.people;
		untrack(() => commands.hostGetV1(host.id)).then(
			now => (cast = now.cast),
			() => {},
		);
	});
	const presetId = $derived(String(parse(host.metaJson).presetId ?? ""));
	const split = (text: string) => text.split(",").map(w => w.trim()).filter(Boolean);
	const save = ({ person, ...rest }: Member, patch: Partial<Omit<Member, "person">>) => app.changeHost(() => commands.hostCastUpsertV1({ hostId: host.id, personId: person.id, name: person.name, cardJson: null, ...rest, ...patch }));
	const add = (name: string) => app.changeHost(() => commands.hostCastUpsertV1({ hostId: host.id, personId: null, name, cardJson: null, always: true, keys: [], aliases: [] }));
	function move(at: number, by: 1 | -1) {
		const ids = cast.map(m => m.person.id);
		[ids[at], ids[at + by]] = [ids[at + by], ids[at]];
		return app.changeHost(() => commands.hostCastReorderV1(host.id, ids));
	}
	function ask(what: "copy" | "lore") {
		picked.clear();
		asking = what;
	}
	async function take() {
		const ids = [...picked];
		const from = book?.id;
		const done = await app.changeHost(() => (asking === "copy" ? commands.hostCastCopyV1(ids, host.id) : commands.hostCastFromLorebookV1({ hostId: host.id, lorebookId: from!, entryIds: ids, original })));
		if (done) asking = null;
	}
	const itemsOf = (member: Member, i: number) => [
		{ label: t("people.edit"), icon: "edit" as const, run: () => app.router.go({ page: "characters", id: member.person.id, edit: true }) },
		{ label: t("cast.earlier", { name: member.person.name }), icon: "up" as const, disabled: i === 0, run: () => void move(i, -1) },
		{ label: t("cast.later", { name: member.person.name }), icon: "down" as const, disabled: i === cast.length - 1, run: () => void move(i, 1) },
		{ label: t("host.copyOut"), icon: "copy" as const, separated: true, run: () => void app.changeHost(() => commands.hostCastCopyV1([member.person.id], null)) },
		{ label: t("host.remove"), icon: "close" as const, danger: true, run: () => void app.changeHost(() => commands.hostCastRemoveV1(host.id, member.person.id)) },
	];
</script>

<section>
	<h2>{t("host.cast")}</h2>
	<p>{t("host.help")}</p>
	{#if cast.length}
		<ul aria-label={t("host.cast")}>
			{#each cast as member, i (member.person.id)}
				<li>
					<details>
						<summary><Face person={member.person} size="2.25rem" /><b>{member.person.name}</b><small>{member.always ? t("host.always") : member.keys.join(", ") || t("host.byName")}</small></summary>
						<div class="fields">
							<div class="row"><span aria-hidden="true">{t("host.always")}</span><Switch label={t("host.alwaysOf", { name: member.person.name })} checked={member.always} onchange={always => save(member, { always })} /></div>
							{#if !member.always}<TextField label={t("host.keys")} value={member.keys.join(", ")} onchange={e => save(member, { keys: split(e.currentTarget.value) })} />{/if}
							<TextField label={t("host.aliases")} value={member.aliases.join(", ")} onchange={e => save(member, { aliases: split(e.currentTarget.value) })} />
						</div>
					</details>
					<Menu icon="dots" label={t("stories.menu", { title: member.person.name })} items={itemsOf(member, i)} />
				</li>
			{/each}
		</ul>
		<Select label={t("host.preset")} value={presetId} options={[{ value: "", label: t("host.noPreset") }, ...app.library.all("preset").map(p => ({ value: p.id, label: p.name }))]} onchange={id => app.savePerson(host.id, { metaJson: JSON.stringify({ ...parse(host.metaJson), presetId: id || undefined }) })} />
		<p>{t("host.presetHelp")}</p>
	{/if}
	<div class="actions">
		<Button onclick={() => (asking = "new")}>{t("host.add")}</Button>
		<Button disabled={!others.length} onclick={() => ask("copy")}>{t("host.copyIn")}</Button>
		<Button disabled={!books.length} onclick={() => ask("lore")}>{t("host.fromLore")}</Button>
	</div>
</section>

{#if asking === "new"}<NameDialog title={t("host.add")} label={t("providers.name")} value="" onsave={name => ((asking = null), void add(name))} onclose={() => (asking = null)} />{/if}
{#if asking === "copy" || asking === "lore"}
	<Dialog title={t(asking === "copy" ? "host.copyIn" : "host.fromLore")} onclose={() => (asking = null)}>
		{#if asking === "lore" && book}
			<Select label={t("host.book")} value={book.id} options={books.map(b => ({ value: b.id, label: b.name }))} onchange={id => ((bookId = id), picked.clear())} />
		{:else}<p>{t("host.copyHelp")}</p>{/if}
		<div class="picks">
			{#each asking === "copy" ? others.map(p => ({ id: p.id, name: p.name, enabled: true })) : entries as one (one.id)}
				<label class:off={!one.enabled}><input type="checkbox" disabled={!one.name} checked={picked.has(one.id)} onchange={e => (e.currentTarget.checked ? picked.add(one.id) : picked.delete(one.id))} />{one.name || t("lore.unnamed")}</label>
			{:else}<p>{t("lore.empty")}</p>{/each}
		</div>
		{#if asking === "lore"}
			<Select label={t("host.original")} value={original} options={(["disable", "delete", "keep"] as const).map(value => ({ value, label: t(`host.original.${value}`) }))} onchange={value => (original = value as Original)} />
		{/if}
		<div class="end"><Button onclick={() => (asking = null)}>{t("common.cancel")}</Button><Button look="primary" disabled={!picked.size} onclick={take}>{t("host.take", { count: String(picked.size) })}</Button></div>
	</Dialog>
{/if}

<style>
	section,
	.fields {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
	p,
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: flex-start;
		padding: var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	details {
		flex: 1;
		min-width: 0;
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		cursor: pointer;
	}
	summary small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.fields {
		padding: var(--space-3) 0 var(--space-1);
		--field: var(--bg-main);
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--fs-secondary);
	}
	.actions,
	.end {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.end {
		justify-content: flex-end;
	}
	.picks {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		max-height: 20rem;
		overflow-y: auto;
	}
	.picks label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	.off {
		opacity: 0.6;
	}
</style>
