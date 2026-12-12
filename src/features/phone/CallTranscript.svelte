<script lang="ts">
	import { ChevronLeft, PhoneOff } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { getAppLocale } from "$lib/utils/i18n";
	import { callDuration, callTime, type CallRecord } from "./callHistory";

	let { record, name, me, onback }: { record: CallRecord; name: string; me: string; onback: () => void } = $props();
	const day = (at: number) => new Date(at).toLocaleDateString(getAppLocale(), { dateStyle: "long" });
	const seconds = $derived(Math.max(0, Math.floor((record.endedAt - record.startedAt) / 1000)));
</script>

<section aria-label={$_("phoneCall.history")}>
	<header>
		<button aria-label={$_("phoneUi.backAria")} onclick={onback}><ChevronLeft /></button>
		<strong>{$_("phoneCall.history")}</strong>
	</header>
	<div class="scroll">
		<div class="summary">
			<PhoneOff size={22} />
			<h2>{name}</h2>
			<span>{record.caller === "user" ? $_("phoneCall.outgoing") : $_("phoneCall.incoming")}</span>
			<span>{day(record.startedAt)} · {callTime(record.startedAt)} – {day(record.endedAt) === day(record.startedAt) ? "" : day(record.endedAt)} {callTime(record.endedAt)}</span>
			{#if record.missed}<span>{$_("phoneCall.missed")}</span>{:else}<span>{$_("phoneCall.duration")} {callDuration(seconds)}</span>{/if}
		</div>
		<ol>
			{#each record.messages as m (m.id)}
				<li class:mine={m.role === "user"}>
					<strong>{m.name || (m.role === "user" ? me : name)}</strong>
					<time>{callTime(m.createdAt)}</time>
					<p>{m.content}</p>
				</li>
			{/each}
		</ol>
	</div>
</section>

<style>
	section { flex: 1; display: flex; flex-direction: column; min-height: 0; background: var(--bg); color: var(--text); }
	header { display: flex; align-items: center; padding: 4px 8px; gap: 6px; border-bottom: 1px solid var(--border); }
	button { display: grid; place-items: center; width: 40px; height: 40px; border: none; color: inherit; background: transparent; cursor: pointer; }
	.scroll { flex: 1; overflow-y: auto; padding: 0 20px 24px; }
	.summary { display: grid; justify-items: center; gap: 6px; padding: 24px 0; color: var(--text-muted); text-align: center; font-size: .9rem; }
	h2 { margin: 0; color: var(--text); overflow-wrap: anywhere; }
	ol { max-width: 42rem; margin: auto; padding: 0; list-style: none; border-top: 1px solid var(--border); user-select: text; }
	li { margin-top: 20px; overflow-wrap: anywhere; }
	.mine strong { color: var(--accent); }
	time { margin-left: 8px; color: var(--text-muted); font-size: .8rem; }
	p { margin: 5px 0; white-space: pre-wrap; line-height: 1.65; }
</style>
