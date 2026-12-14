<script lang="ts">
	import type {
		CharacterTrackerDto,
		ShortTermNoteDto,
		WorldTrackerDto,
	} from "$/ipc/bindings";
	import type { ActorRef } from "$/features/scene/types";
	import { call, commands } from "$shared/ipc/client";
	import { Badge, Button, EmptyState, Input, Select } from "$shared/ui";

	interface Props {
		storyId: string;
		people: ActorRef[];
	}

	let { storyId, people }: Props = $props();

	type LayerView = "short" | "world" | "character";
	let view = $state<LayerView>("short");
	let notes = $state<ShortTermNoteDto[]>([]);
	let world = $state<WorldTrackerDto>({ episodes: [], facts: [] });
	let character = $state<CharacterTrackerDto>({ beliefs: [], memories: [] });
	let selectedOwner = $state<string>("");

	let newNoteKind = $state("goal");
	let newNoteKey = $state("");
	let newNoteBody = $state("");
	let busy = $state(false);

	$effect(() => {
		if (!selectedOwner && people.length > 0) {
			selectedOwner = people[0].id;
		}
	});

	async function reload() {
		if (!storyId) return;
		const [n, w] = await Promise.all([
			call(commands.listShortTermNotes(storyId), { silent: true }).catch(() => null),
			call(commands.listWorldTracker(storyId), { silent: true }).catch(() => null),
		]);
		if (Array.isArray(n)) notes = n;
		if (w) world = w;
		if (selectedOwner) {
			const c = await call(commands.listCharacterTracker(storyId, selectedOwner), { silent: true }).catch(() => null);
			if (c) character = c;
		}
	}

	$effect(() => {
		void storyId;
		void selectedOwner;
		void reload();
	});

	async function addNote() {
		const key = newNoteKey.trim() || `note-${Date.now()}`;
		const body = newNoteBody.trim();
		if (!body || busy) return;
		busy = true;
		try {
			await call(commands.saveShortTermNote(storyId, newNoteKind, key, body, "active"));
			newNoteKey = "";
			newNoteBody = "";
			await reload();
		} finally {
			busy = false;
		}
	}

	async function togglePin(table: string, id: string, pinned: boolean) {
		await call(commands.pinMemoryItem(table, id, !pinned));
		await reload();
	}

	async function suppress(table: string, id: string) {
		await call(commands.suppressMemoryItem(table, id));
		await reload();
	}
</script>

<div class="tracker-wrap">
	<div class="layer-pills" role="tablist" aria-label="3분할 기억">
		<button type="button" role="tab" class="pill" class:on={view === "short"} aria-selected={view === "short"} onclick={() => (view = "short")}>
			단기기억 ({notes.length})
		</button>
		<button type="button" role="tab" class="pill" class:on={view === "world"} aria-selected={view === "world"} onclick={() => (view = "world")}>
			월드 ({world.facts.length + world.episodes.length})
		</button>
		<button type="button" role="tab" class="pill" class:on={view === "character"} aria-selected={view === "character"} onclick={() => (view = "character")}>
			캐릭터 ({character.beliefs.length + character.memories.length})
		</button>
	</div>

	<div class="layer-body">
		{#if view === "short"}
			<div class="note-form">
				<Select
					value={newNoteKind}
					options={[
						{ value: "goal", label: "목표" },
						{ value: "intent", label: "의도" },
						{ value: "rule", label: "규칙" },
						{ value: "turn", label: "전환점" },
					]}
					aria-label="단기기억 종류"
					onchange={(e) => (newNoteKind = e.currentTarget.value)}
				/>
				<Input placeholder="키 (선택)" bind:value={newNoteKey} />
				<Input placeholder="단기기억 내용 입력..." bind:value={newNoteBody} />
				<Button size="sm" variant="primary" disabled={busy || !newNoteBody.trim()} onclick={() => void addNote()}>
					추가
				</Button>
			</div>
			{#if notes.length === 0}
				<EmptyState title="활성 단기기억이 없습니다" description="현재 장면의 의도·목표·규칙을 직접 추가하거나 대화에서 자동 기록됩니다." />
			{:else}
				<ul class="card-list">
					{#each notes as item (item.id)}
						<li class="mem-card">
							<div class="mem-card-head">
								<Badge>{item.kind}</Badge>
								<strong>{item.noteKey}</strong>
								{#if item.pinned}<Badge>고정</Badge>{/if}
							</div>
							<p class="mem-card-text">{item.body}</p>
							<div class="mem-card-actions">
								<Button size="sm" variant="ghost" onclick={() => void togglePin("short_term_notes", item.id, item.pinned)}>
									{item.pinned ? "고정 해제" : "고정"}
								</Button>
								<Button size="sm" variant="ghost" onclick={() => void suppress("short_term_notes", item.id)}>
									숨기기
								</Button>
							</div>
						</li>
					{/each}
				</ul>
			{/if}
		{:else if view === "world"}
			{#if world.facts.length === 0 && world.episodes.length === 0}
				<EmptyState title="월드 트래커가 비어 있습니다" description="진행 중인 사건, 장소, 약속과 닫힌 공유 에피소드가 여기에 쌓입니다." />
			{:else}
				{#if world.facts.length > 0}
					<h4 class="sub-head">세계 사실</h4>
					<ul class="card-list">
						{#each world.facts as fact (fact.id)}
							<li class="mem-card">
								<div class="mem-card-head">
									<Badge>{fact.kind}</Badge>
									<strong>{fact.title}</strong>
									<Badge>{fact.status}</Badge>
								</div>
								{#if fact.detail}<p class="mem-card-text">{fact.detail}</p>{/if}
								<div class="mem-card-actions">
									<Button size="sm" variant="ghost" onclick={() => void togglePin("world_facts", fact.id, fact.pinned)}>
										{fact.pinned ? "고정 해제" : "고정"}
									</Button>
									<Button size="sm" variant="ghost" onclick={() => void suppress("world_facts", fact.id)}>
										숨기기
									</Button>
								</div>
							</li>
						{/each}
					</ul>
				{/if}
				{#if world.episodes.length > 0}
					<h4 class="sub-head">공유 에피소드</h4>
					<ul class="card-list">
						{#each world.episodes as ep (ep.id)}
							<li class="mem-card">
								<div class="mem-card-head">
									<Badge>{ep.storyDate}</Badge>
									<strong>{ep.title}</strong>
								</div>
								<p class="mem-card-text">{ep.summary}</p>
								<div class="mem-card-actions">
									<Button size="sm" variant="ghost" onclick={() => void suppress("episodes", ep.id)}>
										숨기기
									</Button>
								</div>
							</li>
						{/each}
					</ul>
				{/if}
			{/if}
		{:else}
			{#if people.length > 0}
				<div class="owner-bar">
					<Select
						value={selectedOwner}
						options={people.map((p) => ({ value: p.id, label: p.name }))}
						aria-label="캐릭터 선택"
						onchange={(e) => (selectedOwner = e.currentTarget.value)}
					/>
				</div>
			{/if}
			{#if character.beliefs.length === 0 && character.memories.length === 0}
				<EmptyState title="캐릭터 기억이 없습니다" description="이 캐릭터가 믿고 있는 사실, 오해, 감정과 주관적 기억이 여기에 기록됩니다." />
			{:else}
				{#if character.beliefs.length > 0}
					<h4 class="sub-head">신념 · 오해</h4>
					<ul class="card-list">
						{#each character.beliefs as b (b.id)}
							<li class="mem-card">
								<div class="mem-card-head">
									<strong>{b.topicKey}</strong>
									{#if b.isPrivate}<Badge>비밀</Badge>{/if}
									{#if b.sourceKind === "heard"}<Badge>전해 들음</Badge>{/if}
								</div>
								<p class="mem-card-text">{b.value}{b.detail ? ` — ${b.detail}` : ""}</p>
								<div class="mem-card-actions">
									<Button size="sm" variant="ghost" onclick={() => void suppress("character_beliefs", b.id)}>
										숨기기
									</Button>
								</div>
							</li>
						{/each}
					</ul>
				{/if}
				{#if character.memories.length > 0}
					<h4 class="sub-head">주관 기억 · 감정</h4>
					<ul class="card-list">
						{#each character.memories as m (m.id)}
							<li class="mem-card">
								<div class="mem-card-head">
									<strong>{m.topicKey}</strong>
									{#if m.isPrivate}<Badge>비밀</Badge>{/if}
									{#if m.emotion}<Badge>{m.emotion}</Badge>{/if}
								</div>
								<p class="mem-card-text">{m.summary}</p>
								{#if m.tension}<p class="mem-card-tension">미해결: {m.tension}</p>{/if}
								<div class="mem-card-actions">
									<Button size="sm" variant="ghost" onclick={() => void togglePin("character_memories", m.id, m.pinned)}>
										{m.pinned ? "고정 해제" : "고정"}
									</Button>
									<Button size="sm" variant="ghost" onclick={() => void suppress("character_memories", m.id)}>
										숨기기
									</Button>
								</div>
							</li>
						{/each}
					</ul>
				{/if}
			{/if}
		{/if}
	</div>
</div>

<style>
	.tracker-wrap {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
		padding: var(--space-3);
		gap: var(--space-3);
	}
	.layer-pills {
		display: flex;
		gap: var(--space-1);
		flex: none;
	}
	.pill {
		flex: 1;
		height: 28px;
		border: 1px solid var(--border);
		border-radius: var(--radius-xs);
		background: var(--surface-1);
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.pill.on {
		background: var(--accent-soft);
		color: var(--accent-text);
		border-color: var(--accent);
		font-weight: 600;
	}
	.layer-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		overflow-y: auto;
		min-height: 0;
	}
	.note-form,
	.owner-bar {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.sub-head {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-weight: 600;
	}
	.card-list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.mem-card {
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface-1);
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.mem-card-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		font-size: var(--text-sm);
	}
	.mem-card-text {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text);
		white-space: pre-wrap;
	}
	.mem-card-tension {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.mem-card-actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
</style>
