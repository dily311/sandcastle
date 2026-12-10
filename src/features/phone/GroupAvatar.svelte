<script lang="ts">
	// 단체 채팅방 그림 (M68): 멤버 그림을 최대 넷까지 모아 한 칸에
	import { Avatar } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import type { Look } from "./chatPhone.svelte";

	let { members, size = 46 }: { members: Look[]; size?: number } = $props();
	const shown = $derived(members.slice(0, 4));
	const cell = $derived(shown.length <= 1 ? size : Math.floor(size / 2));
</script>

<span class="group-av" class:one={shown.length <= 1} class:two={shown.length === 2} class:three={shown.length === 3} style:width="{size}px" style:height="{size}px" style:--cell="{cell}px" aria-hidden="true">
	{#each shown as m (`${m.kind}:${m.id}`)}
		<Avatar name={m.name} src={fileSrc(m.avatar)} fit={m.avatarFit ?? undefined} color={m.color ?? undefined} size={cell} />
	{:else}
		<Avatar name="?" size={size} />
	{/each}
</span>

<style>
	.group-av {
		display: grid;
		grid-template-columns: repeat(2, 1fr);
		place-items: center;
		flex-shrink: 0;
		overflow: hidden;
		border-radius: 30%;
		background: var(--surface-2);
	}
	.group-av.one {
		grid-template-columns: 1fr;
	}
	/* 칸 크기 (폰 목록의 아바타 크기 규칙은 phoneUi.css에서 단체 그림을 뺌) */
	.group-av:not(.one) > :global(*) {
		width: var(--cell) !important;
		height: var(--cell) !important;
		min-width: 0 !important;
		font-size: calc(var(--cell) * 0.45) !important;
	}
	/* 둘이면 대각선으로 */
	.group-av.two > :global(:last-child) {
		grid-column: 2;
		grid-row: 2;
	}
	/* 셋이면 첫 사람을 위 가운데에 */
	.group-av.three > :global(:first-child) {
		grid-column: 1 / -1;
	}
</style>
