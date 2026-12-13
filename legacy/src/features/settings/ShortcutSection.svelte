<script lang="ts">
	// 단축키 (5-C-1-2): 동작 목록(app/shortcuts.svelte.ts)의 키를 보고 바꾼다. 바꾼 키는 이 기기에만.
	// 바꾸기를 누르면 다음에 누른 키를 기록(Esc 취소). 다른 동작이 쓰는 키면 그 이름을 알리고 받지 않는다.
	import { onDestroy } from "svelte";
	import { _ } from "svelte-i18n";
	import { RotateCcw, X } from "@lucide/svelte";
	import { Button, IconButton } from "$shared/ui";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { ACTIONS, comboOf, displayKeys, shortcuts, type ActionGroup } from "$app/shortcuts.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const GROUPS: { id: ActionGroup; labelKey: string }[] = [
		{ id: "app", labelKey: "settings.shortcutSec.appGroup" },
		{ id: "nav", labelKey: "settings.shortcutSec.navGroup" },
		{ id: "view", labelKey: "settings.shortcutSec.viewGroup" },
	];

	/** 기록 중인 동작 */
	let recordingId = $state<string | null>(null);
	let problem = $state<{ id: string; message: string } | null>(null);

	function startRecording(id: string) {
		recordingId = id;
		problem = null;
		shortcuts.recording = true;
	}
	function stopRecording() {
		recordingId = null;
		shortcuts.recording = false;
	}
	// 키 기록 중 다른 화면으로 이동해도 전역 shortcuts.recording이 잠겨 남지 않도록 반드시 해제한다
	onDestroy(stopRecording);
	function onKey(e: KeyboardEvent) {
		if (!recordingId) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.key === "Escape") return stopRecording();
		const combo = comboOf(e);
		if (!combo) return; // 수정 키만 누름 — 다음 키를 기다림
		// 글자 하나만(수정 키 없이)은 입력칸과 겹쳐 쓸 수 없다
		if (!/^(Mod|Ctrl|Alt)\+/.test(combo) && combo.length === 1) {
			problem = { id: recordingId, message: $_("settings.shortcutSec.needModifier") };
			return stopRecording();
		}
		const other = shortcuts.conflict(combo, recordingId);
		if (other) {
			problem = { id: recordingId, message: $_("settings.shortcutSec.conflict", { values: { name: $_(other.labelKey) } }) };
			return stopRecording();
		}
		shortcuts.set(recordingId, [combo]);
		stopRecording();
	}
</script>

<svelte:window onkeydowncapture={onKey} />

<Section title={$_("settings.shortcutSec.title")} lead={$_("settings.shortcutSec.lead")}>
	{#each GROUPS as g (g.id)}
		<Group title={$_(g.labelKey)}>
			{#each ACTIONS.filter((a) => a.group === g.id) as a (a.id)}
				{@const keys = shortcuts.keysOf(a.id)}
				<Row label={$_(a.labelKey)}>
					<span class="keys">
						{#if recordingId === a.id}
							<span class="recording" role="status">{$_("settings.shortcutSec.pressKeys")}</span>
						{:else if keys.length}
							{#each keys as combo, i (combo)}
								{#if i > 0}<span class="or">/</span>{/if}
								{#each displayKeys(combo) as k (k)}<kbd>{k}</kbd>{/each}
							{/each}
						{:else}
							<span class="none">{$_("settings.shortcutSec.noKey")}</span>
						{/if}
						<Button size="sm" variant="ghost" onclick={() => (recordingId === a.id ? stopRecording() : startRecording(a.id))}>
							{recordingId === a.id ? $_("common.cancel") : $_("settings.shortcutSec.change")}
						</Button>
						{#if keys.length}
							<IconButton size="sm" label={$_("settings.shortcutSec.clear", { values: { name: $_(a.labelKey) } })} onclick={() => shortcuts.set(a.id, [])}><X /></IconButton>
						{/if}
						{#if !shortcuts.isDefault(a.id)}
							<IconButton size="sm" label={$_("settings.shortcutSec.resetOne", { values: { name: $_(a.labelKey) } })} onclick={() => shortcuts.reset(a.id)}><RotateCcw /></IconButton>
						{/if}
					</span>
					{#if problem?.id === a.id}<p class="problem" role="alert">{problem.message}</p>{/if}
				</Row>
			{/each}
		</Group>
	{/each}

	<!-- 입력칸이 정하는 키: 바꿀 수 없음 (보내기 키는 설정 > 대화) -->
	<Group title={$_("settings.shortcutSec.chatGroup")}>
		<Row label={$_("settings.shortcutSec.send")}><span class="keys">{#each appSetting.sendOnEnter ? ["Enter"] : ["Ctrl", "Enter"] as k (k)}<kbd>{k}</kbd>{/each}</span></Row>
		<Row label={$_("settings.shortcutSec.newline")}><span class="keys"><kbd>Shift</kbd><kbd>Enter</kbd></span></Row>
		<Row label={$_("settings.shortcutSec.cancelClose")}><span class="keys"><kbd>Esc</kbd></span></Row>
		<Row label={$_("settings.shortcutSec.backForwardMouse")}><span class="keys"><kbd>Mouse 4</kbd><span class="or">/</span><kbd>Mouse 5</kbd></span></Row>
	</Group>

	<div class="reset-all">
		<Button size="sm" variant="ghost" disabled={!Object.keys(shortcuts.overrides).length} onclick={() => shortcuts.resetAll()}>
			{#snippet icon()}<RotateCcw />{/snippet}
			{$_("settings.shortcutSec.resetAll")}
		</Button>
	</div>
</Section>

<style>
	.keys {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		flex-wrap: wrap;
		justify-content: flex-end;
	}
	.or {
		margin: 0 4px;
		color: var(--text-faint);
	}
	.none,
	.recording {
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.recording {
		color: var(--accent);
	}
	.problem {
		margin: var(--space-1) 0 0;
		color: var(--danger);
		font-size: var(--text-sm);
	}
	.reset-all {
		display: flex;
		justify-content: flex-end;
		margin-top: var(--space-3);
	}
	kbd {
		min-width: 24px;
		padding: 2px 6px;
		border: 1px solid var(--border-strong);
		border-bottom-width: 2px;
		border-radius: 5px;
		background: var(--surface);
		font-family: var(--font-sans);
		font-size: var(--text-xs);
		font-weight: 600;
		text-align: center;
	}
</style>
