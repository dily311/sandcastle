<script lang="ts">
	import { drop } from "$/app/drop";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { pick, stage } from "$/app/files";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";

	/** Pictures of one person by mood. Story cards show them by name. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const expressions = $derived(assetsOf(person).expressions);
	let busy = $state(false);
	const ACCEPT = "image/*,.zip";

	async function add(given?: File[]) {
		const files = given ?? (await pick(ACCEPT, true));
		if (!files.length) return;
		busy = true;
		try {
			const next = [...expressions];
			for (const file of files.filter(f => !/\.zip$/i.test(f.name))) {
				const sha = await app.savePicture(file);
				const label = file.name.replace(/\.[^.]+$/, "").trim();
				if (!sha || !label) continue;
				const at = next.findIndex(e => e.label === label);
				if (at < 0) next.push({ label, blobSha256: sha });
				else next[at] = { label, blobSha256: sha };
			}
			if (next.length !== expressions.length || next.some((e, i) => e !== expressions[i])) await app.setExpressions(person.id, next);
			for (const file of files.filter(f => /\.zip$/i.test(f.name))) {
				const { skipped } = await app.commands.assetsImportZipV1({ targetKind: "person", targetId: person.id, sourcePath: await stage(app.commands, file), replaceAll: false });
				if (skipped.length) showInfo(t("sticker.skipped", { count: String(skipped.length) }));
				await app.load();
			}
		} catch (error) {
			showError(t("error.picture"), error);
		}
		busy = false;
	}
	function rename(at: number, field: HTMLInputElement) {
		const label = field.value.trim();
		if (!label || expressions.some((e, i) => i !== at && e.label === label)) return void (field.value = expressions[at].label);
		void app.setExpressions(person.id, expressions.map((e, i) => (i === at ? { ...e, label } : e)));
	}
</script>

<section {@attach drop(ACCEPT, add)}>
	<h2>{t("people.expressions")}</h2>
	<p>{t("people.expressionsHelp")}</p>
	{#if expressions.length}
		<ul>
			{#each expressions as one, i (one.label)}
				<li>
					<Picture sha256={one.blobSha256} />
					<div><input aria-label={t("people.expressionName", { name: one.label })} value={one.label} onchange={e => rename(i, e.currentTarget)} /><IconButton icon="close" label={t("side.delete", { name: one.label })} onclick={() => app.setExpressions(person.id, expressions.filter((_, at) => at !== i))} /></div>
				</li>
			{/each}
		</ul>
	{/if}
	<div><Button disabled={busy} onclick={() => add()}><Icon name="plus" small />{t(busy ? "people.importing" : "people.addExpressions")}</Button></div>
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	h2 {
		font: var(--text-section);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		overflow: hidden;
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	li :global(img) {
		width: 100%;
		aspect-ratio: 1;
		object-fit: cover;
		object-position: top;
	}
	li div {
		display: flex;
		align-items: center;
	}
	input {
		flex: 1;
		min-width: 0;
		padding: var(--space-8) var(--space-12);
		border: 0;
		background: transparent;
		font: var(--text-body);
	}
</style>
