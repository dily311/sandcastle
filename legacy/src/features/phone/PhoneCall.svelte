<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Mic, MicOff, PhoneOff, Send, Volume2, VolumeX } from "@lucide/svelte";
	import { incoming } from "./incoming.svelte";
	import { phone } from "./phone.svelte";
	import { callDuration } from "./callHistory";
	import { library } from "$features/character/library.svelte";
	import { Avatar } from "$shared/ui";
	import { getAppLocale } from "$lib/utils/i18n";
	import type { ChatSession } from "$features/character/session.svelte";

	interface Recognition {
		lang: string;
		start(): void;
		stop(): void;
		abort(): void;
		onresult: (e: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void;
		onend: () => void;
		onerror: () => void;
	}
	type Recognizer = new () => Recognition;
	const host = window as Window & { SpeechRecognition?: Recognizer; webkitSpeechRecognition?: Recognizer };
	const Recognize = host.SpeechRecognition ?? host.webkitSpeechRecognition;
	const synth = window.speechSynthesis;
	const lang = getAppLocale() === "ko" ? "ko-KR" : "en-US";
	let { session, name, avatar, incomingId, onend }: { incomingId?: string; session: ChatSession; name: string; avatar: string | null; onend: () => void } = $props();

	// svelte-ignore state_referenced_locally
	const callId = incomingId ?? crypto.randomUUID();
	const started = Date.now();
	let sent = false;
	let elapsed = $state(0);
	let draft = $state("");
	let caption = $state("");
	let error = $state("");
	let listening = $state(false);
	let speaker = $state(true);
	let pending = $state(false);
	let voice = $state.raw<SpeechSynthesisVoice | undefined>();
	let recognition: Recognition | undefined;
	let closed = false;
	let speaking = false;

	onMount(() => {
		incoming.active = true;
		incoming.ringing = null;
		const timer = setInterval(() => (elapsed = Math.floor((Date.now() - started) / 1000)), 1000);
		const refresh = () => {
			voice = synth?.getVoices().find((v) => v.localService && v.lang.toLowerCase().startsWith(lang.slice(0, 2)));
		};
		refresh();
		synth?.addEventListener("voiceschanged", refresh);
		if (incomingId) void send(true);
		return () => {
			clearInterval(timer);
			synth?.removeEventListener("voiceschanged", refresh);
		};
	});

	function hush() {
		if (speaking) synth?.cancel();
		speaking = false;
	}
	function finish() {
		if (closed) return;
		closed = true;
		incoming.active = false;
		recognition?.abort();
		hush();
		if (pending && session.busy) session.cancel();
		if (sent) {
			const times = { caller: incomingId ? "character" : "user", startedAt: started, endedAt: Date.now() };
			void library.patchMeta(session.convId, { phoneCalls: { [callId]: times } })
				.then(() => phone.setPreview(session.convId, session.messages))
				.catch(() => {});
		}
	}
	onDestroy(finish);

	function listen() {
		if (recognition) return recognition.stop();
		if (!Recognize || pending || closed) return;
		hush();
		error = "";
		try {
			const input = new Recognize();
			recognition = input;
			input.lang = lang;
			input.onresult = (e) => {
				if (!closed && recognition === input) draft = [draft, e.results[0]?.[0]?.transcript].filter(Boolean).join(" ");
			};
			input.onend = () => {
				if (recognition === input) {
					listening = false;
					recognition = undefined;
				}
			};
			input.onerror = () => { if (!closed) error = $_("phoneCall.error"); };
			input.start();
			listening = true;
		} catch {
			recognition = undefined;
			listening = false;
			error = $_("phoneCall.error");
		}
	}

	async function send(greeting = false) {
		const text = greeting ? "" : draft.trim();
		if ((!text && !greeting) || listening || pending || session.busy || closed) return;
		hush();
		pending = true;
		draft = caption = error = "";
		try {
			sent = true;
			await session.send(text, [], [], false, { callId }, (reply) => {
				if (closed) return;
				caption = reply.trim();
				if (!speaker || !voice || !caption) return;
				const speech = new SpeechSynthesisUtterance(caption);
				speech.lang = lang;
				speech.voice = voice;
				speech.onend = () => (speaking = false);
				speech.onerror = () => (speaking = false);
				speaking = true;
				synth.speak(speech);
			});
			if (!closed && !caption) error = $_("phoneCall.failed");
		} finally {
			pending = false;
		}
	}
</script>

<section class="call-page" aria-label={$_("phoneCall.title")}>
	<header>{$_("phoneCall.title")}</header>
	<div class="call">
		<Avatar {name} src={avatar} size={96} />
		<strong>{name}</strong>
		<time>{callDuration(elapsed)}</time>
		<div class="caption" aria-live="polite">{error || (pending ? $_("phoneCall.sending") : listening ? $_("phoneCall.listening") : caption || $_("phoneCall.hint"))}</div>
	</div>
	<div class="controls">
		<div class="actions">
			<button disabled={!Recognize || pending} aria-pressed={listening} aria-label={listening ? $_("phoneCall.stop") : $_("phoneCall.mic")} onclick={listen}>{#if listening}<MicOff />{:else}<Mic />{/if}</button>
			<button class="end" aria-label={$_("phoneCall.end")} onclick={() => { finish(); onend(); }}><PhoneOff /></button>
			<button disabled={!voice} aria-pressed={speaker && !!voice} aria-label={$_("phoneCall.speaker")} onclick={() => { speaker = !speaker; if (!speaker) hush(); }}>{#if voice && speaker}<Volume2 />{:else}<VolumeX />{/if}</button>
		</div>
		<form onsubmit={(e) => { e.preventDefault(); void send(); }}>
			<input bind:value={draft} aria-label={$_("phoneCall.placeholder")} placeholder={$_("phoneCall.placeholder")} />
			<button disabled={session.busy || listening || pending || !draft.trim()} aria-label={$_("phoneCall.send")}><Send /></button>
		</form>
		<small>{Recognize ? $_("phoneCall.privacy") : $_("phoneCall.noMic")} {#if !voice}{$_("phoneCall.noVoice")}{/if}</small>
	</div>
</section>

<style>
	.call-page {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		min-height: 0;
		overflow-y: auto;
		padding: var(--space-4);
		background: radial-gradient(ellipse at 50% 28%, color-mix(in oklab, var(--accent) 16%, transparent), transparent 70%), var(--bg);
		color: var(--text);
		text-align: center;
	}
	header { color: var(--text-muted); font-size: .9rem; }
	.call, .controls { display:flex; flex-direction:column; align-items:center; gap:var(--space-3); width:min(100%, 28rem); }
	.call { flex:1; justify-content:center; padding:var(--space-4) 0; }
	strong { font-size:1.4rem; overflow-wrap:anywhere; }
	.controls { padding-bottom:env(safe-area-inset-bottom); }
	time,small { color:var(--text-muted); font-variant-numeric:tabular-nums; }
	.caption { width:100%; max-height:28vh; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere; line-height:1.6; }
	.actions, form { display:flex; align-items:center; gap:var(--space-3); }
	form { width:100%; }
	input { min-width:0; flex:1; background:var(--surface-2); border:1px solid var(--border); border-radius:var(--radius-md); padding:10px; color:var(--text); }
	button { display:grid; place-items:center; border:0; border-radius:50%; width:44px; height:44px; background:var(--surface-2); color:var(--text); cursor:pointer; }
	button[aria-pressed=true],form button { background:var(--accent-soft); color:var(--accent); }
	button.end { background:#c9384b; color:white; width:52px; height:52px; }
	button:disabled { opacity:.45; cursor:default; }
</style>
