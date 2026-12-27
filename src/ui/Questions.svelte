<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";
	import { questions, type Question } from "./asking.svelte";
	import TextField from "./TextField.svelte";

	const now = $derived<Question | undefined>(questions[0]);
	let text = $state("");
	let picked = $state<string[]>([]);
	$effect(() => {
		text = now?.value ?? "";
		picked = [];
	});
</script>

{#if now}
	{@const question = now}
	<Dialog title={question.title} onclose={() => question.answer(question.kind === "confirm" && !question.no ? "1" : null)}>
		{#if question.body}<p>{question.body}</p>{/if}
		{#if question.kind === "choose"}
			<div class="choices">
				{#each question.choices ?? [] as choice, i (i)}
					{#if question.multiple}<label><input type="checkbox" value={choice} bind:group={picked} />{choice}</label>
					{:else}<Button onclick={() => question.answer(choice)}>{choice}</Button>{/if}
				{/each}
			</div>
			{#if question.multiple}<Button look="primary" onclick={() => question.answer(JSON.stringify(picked))}>{t("slash.done")}</Button>{/if}
		{:else}
			<form onsubmit={e => (e.preventDefault(), question.answer(question.kind === "text" ? text : "1"))}>
				{#if question.kind === "text"}<TextField label={question.title} bare placeholder={question.placeholder} bind:value={text} />{/if}
				<div>
					{#if question.no || question.kind === "text"}<Button onclick={() => question.answer(null)}>{question.no ?? t("common.cancel")}</Button>{/if}
					<Button look="primary" type="submit">{question.yes ?? t("slash.done")}</Button>
				</div>
			</form>
		{/if}
	</Dialog>
{/if}

<style>
	p {
		white-space: pre-line;
	}
	form,
	.choices {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.choices {
		gap: var(--space-8);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-property);
	}
	form div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
