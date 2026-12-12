<script lang="ts">
	// 채팅 화면 맨 뒤에 깔리는 파티클 층. 글자를 가리지 않고 클릭도 받지 않는다.
	import { onDestroy } from "svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { reducedMotion } from "$shared/motion";
	import { choiceFor, plan, type ConcreteKind } from "./model";
	import type { Field } from "./engine";

	let { characterId }: { characterId: string | null | undefined } = $props();

	let host = $state<HTMLDivElement>();
	let field: Field | null = null;
	let running = "";
	let token = 0;

	const wanted = $derived.by(() => {
		if (!plugins.on("particles")) return null;
		const choice = choiceFor(appSetting.value?.particles, characterId);
		return plan(choice, { now: new Date(), mobile: /Android/i.test(navigator.userAgent), reducedMotion: reducedMotion() });
	});

	function stop() {
		token++;
		field?.destroy();
		field = null;
		running = "";
	}

	$effect(() => {
		const el = host;
		const w = wanted;
		if (!el || !w) {
			stop();
			return;
		}
		const key = `${w.kind}:${w.count}`;
		if (key === running) return;
		stop();
		running = key;
		const mine = ++token;
		// pixi는 켰을 때만 불러온다 (꺼져 있으면 번들도 읽지 않음)
		void import("./engine")
			.then(async ({ startField }) => {
				const f = await startField(el, w.kind as ConcreteKind, w.count);
				if (mine !== token) f.destroy();
				else field = f;
			})
			.catch(() => {
				// 꾸밈일 뿐이라 알리지 않는다. 같은 설정이 다시 들어오면 새로 시도하도록 풀어 둔다
				if (mine === token) running = "";
			});
	});

	onDestroy(stop);
</script>

<div class="particles" bind:this={host} aria-hidden="true"></div>

<style>
	.particles {
		position: absolute;
		inset: 0;
		z-index: 0;
		pointer-events: none;
		overflow: hidden;
	}
</style>
