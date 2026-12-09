<script lang="ts">
	// SillyTavern 전체 데이터 가져오기 후 동명 페르소나가 감지되었을 때,
	// 캐릭터마다 어떤 페르소나로 매칭할지 사용자가 고르는 다이얼로그.
	import { _ } from "svelte-i18n";
	import type { AmbiguousCharacterPersona, DuplicatePersonaGroup } from "$ipc/bindings";
	import { Avatar, Button, Dialog, ProfilePicker, type ProfileOption } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library, type Persona } from "$features/character/library.svelte";

	interface Props {
		open: boolean;
		groups: DuplicatePersonaGroup[];
		items: AmbiguousCharacterPersona[];
		onclose: () => void;
		onapplied?: () => void | Promise<void>;
	}

	let { open, groups, items, onclose, onapplied }: Props = $props();

	const keyOf = (item: AmbiguousCharacterPersona) => `${item.characterId}\0${item.personaName.toLowerCase()}`;

	let selected = $state<Record<string, string>>({});
	let bindCharacter = $state(true);
	let saving = $state(false);

	$effect(() => {
		if (!open) return;
		const next: Record<string, string> = {};
		for (const item of items) {
			const k = keyOf(item);
			const group = groups.find((g) => g.name.trim().toLowerCase() === item.personaName.trim().toLowerCase());
			next[k] = item.suggestedPersonaId ?? group?.personaIds[0] ?? library.personas[0]?.id ?? "";
		}
		selected = next;
		bindCharacter = true;
	});

	function personaSummary(p: Persona): string {
		const parts: string[] = [];
		if (p.alias?.trim()) parts.push(p.alias.trim());
		const desc = p.description?.replace(/\s+/g, " ").trim();
		if (desc) parts.push(desc.length > 48 ? `${desc.slice(0, 48)}…` : desc);
		return parts.join(" · ") || $_("settings.dataSec.stPersonaMapNoDesc");
	}

	function toOption(p: Persona, group: string): ProfileOption {
		return {
			id: p.id,
			name: p.name,
			display: personaSummary(p),
			avatar: p.avatar,
			avatarFit: p.avatarFit,
			color: p.color,
			description: p.description,
			group,
		};
	}

	function optionsFor(personaName: string): ProfileOption[] {
		const lower = personaName.trim().toLowerCase();
		const group = groups.find((g) => g.name.trim().toLowerCase() === lower);
		const candSet = new Set(group?.personaIds ?? []);
		const candidates = library.personas.filter((p) => candSet.has(p.id) || p.name.trim().toLowerCase() === lower);
		const others = library.personas.filter((p) => !candidates.some((c) => c.id === p.id));
		return [
			...candidates.map((p) => toOption(p, $_("settings.dataSec.stPersonaMapCandidates"))),
			...others.map((p) => toOption(p, $_("settings.dataSec.stPersonaMapOthers"))),
		];
	}

	const grouped = $derived.by(() => {
		const map = new Map<string, { personaName: string; candidateCount: number; rows: AmbiguousCharacterPersona[] }>();
		for (const item of items) {
			const lower = item.personaName.trim().toLowerCase();
			let entry = map.get(lower);
			if (!entry) {
				const g = groups.find((x) => x.name.trim().toLowerCase() === lower);
				entry = { personaName: g?.name ?? item.personaName, candidateCount: g?.personaIds.length ?? 2, rows: [] };
				map.set(lower, entry);
			}
			entry.rows.push(item);
		}
		return [...map.values()];
	});

	function applyGroupAll(rows: AmbiguousCharacterPersona[], personaId: string) {
		const next = { ...selected };
		for (const row of rows) {
			next[keyOf(row)] = personaId;
		}
		selected = next;
	}

	async function apply() {
		saving = true;
		try {
			const mappings = items
				.map((item) => {
					const personaId = selected[keyOf(item)];
					if (!personaId) return null;
					return {
						characterId: item.characterId,
						personaName: item.personaName,
						personaId,
						conversationIds: item.conversationIds,
						bindCharacter,
					};
				})
				.filter((x): x is NonNullable<typeof x> => x !== null);
			if (!mappings.length) return onclose();
			const updatedMessages = await call(commands.applyCharacterPersonaMappings(mappings), { source: "data" });
			await library.load();
			toasts.success($_("settings.dataSec.stPersonaMapApplied", { values: { chars: mappings.length, messages: updatedMessages } }));
			await onapplied?.();
			onclose();
		} finally {
			saving = false;
		}
	}
</script>

<Dialog {open} title={$_("settings.dataSec.stPersonaMapTitle")} description={$_("settings.dataSec.stPersonaMapDesc")} size="md" {onclose}>
	<div class="groups">
		{#each grouped as g (g.personaName.toLowerCase())}
			{@const opts = optionsFor(g.personaName)}
			<section class="group">
				<header class="group-head">
					<b class="group-title">{$_("settings.dataSec.stPersonaMapGroup", { values: { name: g.personaName, count: g.candidateCount } })}</b>
					{#if g.rows.length > 1}
						<div class="bulk">
							<span class="bulk-lbl">{$_("settings.dataSec.stPersonaMapApplyAll")}</span>
							<div class="bulk-picker">
								<ProfilePicker
									options={opts}
									value={selected[keyOf(g.rows[0])]}
									label={$_("settings.dataSec.stPersonaMapApplyAll")}
									onchange={(id) => applyGroupAll(g.rows, id)}
								/>
							</div>
						</div>
					{/if}
				</header>
				<div class="rows">
					{#each g.rows as item (keyOf(item))}
						{@const ch = library.character(item.characterId)}
						<div class="row">
							<div class="char">
								<Avatar name={ch?.name ?? item.characterName} src={fileSrc(ch?.avatar)} fit={ch?.avatarFit} size={36} />
								<div class="char-meta">
									<b>{ch?.name ?? item.characterName}</b>
									<small>{$_("settings.dataSec.stPersonaMapStats", { values: { chats: item.conversationIds.length, messages: item.messageCount } })}</small>
								</div>
							</div>
							<div class="picker">
								<ProfilePicker
									options={opts}
									value={selected[keyOf(item)]}
									label={ch?.name ?? item.characterName}
									onchange={(id) => (selected = { ...selected, [keyOf(item)]: id })}
								/>
							</div>
						</div>
					{/each}
				</div>
			</section>
		{/each}
	</div>

	<label class="bind-check">
		<input type="checkbox" bind:checked={bindCharacter} />
		<span>{$_("settings.dataSec.stPersonaMapBindChar")}</span>
	</label>

	{#snippet footer()}
		<Button variant="ghost" disabled={saving} onclick={onclose}>{$_("settings.dataSec.stPersonaMapLater")}</Button>
		<Button variant="primary" loading={saving} disabled={saving} onclick={apply}>{$_("settings.dataSec.stPersonaMapApply")}</Button>
	{/snippet}
</Dialog>

<style>
	.groups {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		max-height: 56vh;
		overflow-y: auto;
		padding: var(--space-1);
	}
	.group {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.group-head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding-bottom: var(--space-1);
		border-bottom: 1px solid var(--border);
	}
	.group-title {
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.bulk {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.bulk-lbl {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.bulk-picker {
		width: 210px;
	}
	.rows {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface-alt, var(--surface));
	}
	.char {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 140px;
		flex: 1 1 160px;
	}
	.char-meta {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.char-meta b {
		font-size: var(--text-sm);
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.char-meta small {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.picker {
		flex: 1 1 220px;
		min-width: 200px;
		max-width: 300px;
	}
	.bind-check {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-top: var(--space-3);
		font-size: var(--text-sm);
		cursor: pointer;
	}
</style>
