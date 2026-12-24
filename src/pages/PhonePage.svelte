<script lang="ts">
	import PersonaEditor from "$/app/PersonaEditor.svelte";
	import Phone from "$/app/side/Phone.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Select from "$/ui/Select.svelte";

	/** The persona's own phone, outside every story: anyone can be written to. */
	const app = useApp();
	const persona = $derived(app.phoneHolder);
	const personas = $derived(app.people.filter(p => p.kind === "persona"));
	let making = $state(false);
	const daily = $derived(app.dailyOf(persona?.id));
	$effect(() => {
		if (app.loaded && persona && !daily) void app.ensureDaily(persona.id);
	});
	$effect(() => {
		if (daily) void app.library.open(daily.id);
	});
</script>

{#snippet chooser()}{#if personas.length > 1}<Select fill label={t("phone.whose")} value={persona!.id} options={personas.map(p => ({ value: p.id, label: p.name, person: p }))} onchange={app.holdPhone} />{/if}{/snippet}

{#if daily}
	<div class="page">
		<div class="device">{#key daily.id}<Phone story={daily} bare {chooser} />{/key}</div>
	</div>
{:else if app.loaded && !persona}
	<EmptyState title={t("phone.noPersona")} body={t("phone.needsPersona")}><Button look="primary" onclick={() => (making = true)}>{t("people.newPersona")}</Button></EmptyState>
{/if}
{#if making}<PersonaEditor onclose={() => (making = false)} />{/if}

<style>
	.page {
		display: flex;
		flex: 1;
		align-items: center;
		justify-content: center;
		min-height: 0;
		padding: var(--space-2) var(--space-3) var(--space-5);
	}
	.device {
		width: 24rem;
		height: min(48rem, 100%);
		overflow: hidden;
		border: 0.5rem solid var(--text-primary);
		border-radius: 2.5rem;
	}
	/* On a phone, the phone is the screen. */
	@media (max-width: 900px) {
		.page {
			padding: 0;
		}
		.device {
			width: 100%;
			height: 100%;
			border: 0;
			border-radius: 0;
		}
	}
</style>
