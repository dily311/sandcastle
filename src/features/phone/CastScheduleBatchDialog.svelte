<script lang="ts">
	// 다인봇 출연진 단체 AI 일과 생성 창: 세계관과 선택한 출연진들의 일과를 한 번의 AI 호출로 함께 생성한다
	import { _ } from "svelte-i18n";
	import { Sparkles } from "@lucide/svelte";
	import { Avatar, Button, Dialog } from "$shared/ui";
	import type { AvatarFit } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { toasts } from "$shared/stores/toast.svelte";
	import ScheduleDot from "./ScheduleDot.svelte";
	import { phoneSchedule, scheduleKey } from "./schedule.svelte";

	export interface BatchCastPerson {
		id: string;
		name: string;
		avatar: string | null;
		fit: AvatarFit | null;
		color: string | null;
		/** 일과 열쇠 (대화 안이면 그 대화방 몫일 수 있음, M97-12). 없으면 공통 */
		key?: string;
	}

	let {
		open = $bindable(false),
		characterId,
		hostConversationId = null,
		members,
		ondone,
	}: {
		open?: boolean;
		characterId: string;
		/** 대화에서 열면 그 대화방: 대화방 몫 일과가 있는 사람은 그것을 새로 만듦 */
		hostConversationId?: string | null;
		members: BatchCastPerson[];
		ondone?: () => void;
	} = $props();

	let selected = $state<Set<string>>(new Set());
	const keyOf = (m: BatchCastPerson) => m.key ?? scheduleKey("cast", m.id)!;
	let running = $state(false);

	// 창이 열릴 때 출연진들의 현재 스케줄 상태를 불러오고, 일정이 없는 인물이 있으면 그들부터, 모두 있으면 전체 선택
	$effect(() => {
		if (!open) return;
		const keys = members.map(keyOf);
		void phoneSchedule.refresh(keys).then(() => {
			const empty = members.filter((m) => !phoneSchedule.statuses[keyOf(m)]);
			selected = new Set((empty.length ? empty : members).map((m) => m.id));
		});
	});

	function toggle(id: string) {
		const next = new Set(selected);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		selected = next;
	}
	function selectAll() {
		selected = new Set(members.map((m) => m.id));
	}
	function selectEmpty() {
		selected = new Set(members.filter((m) => !phoneSchedule.statuses[keyOf(m)]).map((m) => m.id));
	}

	async function run() {
		const ids = members.map((m) => m.id).filter((id) => selected.has(id));
		if (!ids.length) return;
		running = true;
		try {
			const res = await call(commands.generateCastSchedules(characterId, ids, hostConversationId), { source: "phone" });
			const keys = res.flatMap((r) => members.filter((m) => m.id === r.memberId).map(keyOf));
			if (keys.length) await phoneSchedule.refresh(keys);
			toasts.success($_("phoneSchedule.batchDone", { values: { count: res.length } }));
			ondone?.();
			open = false;
		} finally {
			running = false;
		}
	}
</script>

<Dialog bind:open title={$_("phoneSchedule.batchTitle")} size="md">
	<div class="batch">
		<p class="desc">{$_("phoneSchedule.batchDesc")}</p>
		<div class="quick">
			<Button size="sm" variant="ghost" onclick={selectAll}>{$_("phoneSchedule.batchSelectAll")}</Button>
			<Button size="sm" variant="ghost" onclick={selectEmpty}>{$_("phoneSchedule.batchSelectEmpty")}</Button>
		</div>
		<ul class="list">
			{#each members as m (m.id)}
				{@const sKey = keyOf(m)}
				{@const hasSched = !!phoneSchedule.statuses[sKey]}
				<li>
					<label class="row">
						<input type="checkbox" checked={selected.has(m.id)} onchange={() => toggle(m.id)} />
						<Avatar name={m.name} src={fileSrc(m.avatar)} fit={m.fit} color={m.color} size={28} />
						<span class="info">
							<strong class="name">{m.name}</strong>
							{#if hasSched}
								<ScheduleDot characterId={sKey} compact />
							{/if}
						</span>
					</label>
				</li>
			{/each}
		</ul>
		<p class="cost">{$_("phoneSchedule.aiMakeCost")}</p>
	</div>
	{#snippet footer()}
		<Button variant="ghost" disabled={running} onclick={() => (open = false)}>{$_("common.cancel")}</Button>
		<Button loading={running} disabled={selected.size === 0} onclick={run}>
			{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSchedule.batchRun", { values: { count: selected.size } })}
		</Button>
	{/snippet}
</Dialog>

<style>
	.batch {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.desc {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.quick {
		display: flex;
		gap: var(--space-1);
		flex-wrap: wrap;
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: 4px;
		max-height: 320px;
		overflow-y: auto;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		cursor: pointer;
	}
	.row:hover {
		background: var(--surface-hover);
	}
	.info {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
		flex: 1;
	}
	.name {
		font-size: var(--text-sm);
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.cost {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
</style>
