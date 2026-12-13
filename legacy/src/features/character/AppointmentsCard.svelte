<script lang="ts">
	// 약속 (5-O-6-2, ADR-041 ⑥): 대화 캐릭터 × 페르소나의 약속. 직접 적고·끝냄 표시·지우기.
	// 다가오는 약속(예정)은 스케줄 기능이 켜진 동안 대화 프롬프트에 들어간다
	import { _ } from "svelte-i18n";
	import { Plus, Trash2 } from "@lucide/svelte";
	import { IconButton, Input } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import type { Appointment } from "$ipc/bindings";

	let { characterId, personaId, conversationId = null }: { characterId: string; personaId: string; conversationId?: string | null } = $props();
	const src = { source: "schedule" };

	let list = $state<Appointment[]>([]);
	async function load() {
		list = await call(commands.listAppointments(characterId, personaId), { ...src, silent: true }).catch(() => []);
	}
	$effect(() => {
		void characterId;
		void personaId;
		void load();
	});

	// 새 약속: 기본은 내일 이 시각
	const pad = (n: number) => String(n).padStart(2, "0");
	const local = (ms: number) => {
		const d = new Date(ms);
		return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
	};
	let when = $state(local(Date.now() + 24 * 3600 * 1000));
	let title = $state("");
	async function add() {
		const at = new Date(when).getTime();
		if (!title.trim() || !Number.isFinite(at)) return;
		await call(commands.saveAppointment({ id: null, characterId, personaId, at, title: title.trim(), status: "planned", source: "user", conversationId }), src);
		title = "";
		await load();
	}
	async function toggle(a: Appointment) {
		await call(commands.saveAppointment({ ...a, conversationId: a.conversationId ?? null, status: a.status === "done" ? "planned" : "done" }), src);
		await load();
	}
	async function remove(a: Appointment) {
		if (!(await confirmAction({ title: $_("appointments.deleteTitle"), message: a.title, confirmLabel: $_("common.delete"), danger: true }))) return;
		await call(commands.deleteAppointment(a.id), src);
		await load();
	}
	const fmt = (ms: number) => new Date(ms).toLocaleString([], { month: "numeric", day: "numeric", weekday: "short", hour: "2-digit", minute: "2-digit" });
	const now = Date.now();
</script>

<section class="appts sc-appointments">
	<h4>{$_("appointments.heading")}</h4>
	{#each list as a (a.id)}
		<div class="row" class:done={a.status !== "planned"} class:past={a.status === "planned" && a.at < now}>
			<input type="checkbox" checked={a.status === "done"} aria-label={$_("appointments.doneAria", { values: { title: a.title } })} onchange={() => void toggle(a)} />
			<span class="when">{fmt(a.at)}</span>
			<span class="title">{a.title}{#if a.source === "ai"}<small>{$_("appointments.byAi")}</small>{/if}</span>
			<IconButton size="sm" label={$_("appointments.deleteAria", { values: { title: a.title } })} onclick={() => void remove(a)}><Trash2 /></IconButton>
		</div>
	{/each}
	<form
		class="add"
		onsubmit={(e) => {
			e.preventDefault();
			void add();
		}}
	>
		<Input type="datetime-local" bind:value={when} aria-label={$_("appointments.whenAria")} />
		<Input bind:value={title} placeholder={$_("appointments.titlePlaceholder")} aria-label={$_("appointments.titlePlaceholder")} />
		<IconButton size="sm" type="submit" label={$_("appointments.add")} disabled={!title.trim()}><Plus /></IconButton>
	</form>
</section>

<style>
	.appts {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h4 {
		margin: 0;
		font-size: var(--text-sm);
	}
	.row {
		display: grid;
		grid-template-columns: auto auto minmax(0, 1fr) auto;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.when {
		color: var(--text-muted);
		font-size: var(--text-xs);
		white-space: nowrap;
	}
	.title {
		overflow-wrap: anywhere;
	}
	.title small {
		margin-left: var(--space-1);
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.done .title {
		text-decoration: line-through;
		color: var(--text-faint);
	}
	.past .when {
		color: var(--warning);
	}
	.add {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-1);
	}
	.add > :global(:last-child) {
		justify-self: end;
	}
</style>
