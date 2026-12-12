<script lang="ts">
	// 설정 → 대화 → 카드 프레임 (카드 프레임 플러그인): 텍스트 이미지 카드의 사용자 프레임 추가·편집·삭제.
	// 사용자가 쓴 HTML·CSS는 화면(DOM)에 넣지 않는다. 미리보기도 카드와 같은 길(정화 → SVG 그림 → png)로 그린다
	import { Pencil, Plus, Trash2 } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { Button, Dialog, IconButton, Input, Textarea } from "$shared/ui";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { FRAME_LIMITS, STARTER_FRAME, newFrameId, type CardFrame } from "$features/character/cardFrame";
	import { renderCard } from "$features/character/textCard";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const frames = $derived(appSetting.value?.cardFrames ?? []);

	/** 고치는 중인 프레임 (새로 만들 때는 목록에 없는 id) */
	let draft = $state<CardFrame | null>(null);
	const isNew = $derived(!!draft && !frames.some((f) => f.id === draft!.id));

	function add() {
		if (frames.length >= FRAME_LIMITS.count) {
			toasts.error($_("settings.cardFrames.tooMany", { values: { n: FRAME_LIMITS.count } }));
			return;
		}
		draft = { id: newFrameId(), name: "", ...STARTER_FRAME };
	}
	const edit = (f: CardFrame) => (draft = { ...f });

	async function save() {
		if (!draft) return;
		const next: CardFrame = { ...draft, name: draft.name.trim().slice(0, FRAME_LIMITS.name) || $_("textCard.frameUnnamed") };
		const list = isNew ? [...frames, next] : frames.map((f) => (f.id === next.id ? next : f));
		await appSetting.update({ cardFrames: list });
		draft = null;
	}

	async function remove(f: CardFrame) {
		const ok = await confirmAction({
			title: $_("settings.cardFrames.deleteTitle"),
			message: $_("settings.cardFrames.deleteMsg", { values: { name: f.name } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		await appSetting.update({ cardFrames: frames.filter((x) => x.id !== f.id) });
	}

	// 미리보기: 고칠 때마다 잠깐 기다렸다 다시 그림 (늦게 끝난 옛 결과는 버림)
	let preview = $state("");
	let seq = 0;
	$effect(() => {
		if (!draft) {
			preview = "";
			return;
		}
		const frame = { html: draft.html, css: draft.css };
		const my = ++seq;
		const t = setTimeout(() => {
			void renderCard({
				text: $_("settings.cardFrames.sampleText"),
				speaker: $_("settings.cardFrames.sampleSpeaker"),
				caption: $_("settings.cardFrames.sampleCaption"),
				imgRatio: "1:1",
				design: "none",
				style: "theme",
				font: "app",
				bold: 500,
				align: "start",
				size: 0,
				background: null,
				frame,
			}).then((cv) => {
				if (my === seq) preview = cv.toDataURL("image/png");
			});
		}, 300);
		return () => clearTimeout(t);
	});
</script>

<Group title={$_("settings.cardFrames.group")} help={$_("settings.cardFrames.help")}>
	{#each frames as f (f.id)}
		<Row label={f.name} nowrap>
			<div class="actions">
				<IconButton label={$_("settings.cardFrames.editAria", { values: { name: f.name } })} onclick={() => edit(f)}><Pencil /></IconButton>
				<IconButton label={$_("settings.cardFrames.deleteAria", { values: { name: f.name } })} onclick={() => remove(f)}><Trash2 /></IconButton>
			</div>
		</Row>
	{:else}
		<Row label={$_("settings.cardFrames.empty")} desc={$_("settings.cardFrames.emptyDesc")} />
	{/each}
	<div class="add">
		<Button size="sm" variant="secondary" onclick={add}>{#snippet icon()}<Plus />{/snippet}{$_("settings.cardFrames.add")}</Button>
	</div>
</Group>

<Dialog open={!!draft} title={isNew ? $_("settings.cardFrames.addTitle") : $_("settings.cardFrames.editTitle")} size="xl" onclose={() => (draft = null)}>
	{#if draft}
		<div class="layout">
			<div class="fields">
				<label class="field">
					<span>{$_("settings.cardFrames.nameLabel")}</span>
					<Input bind:value={draft.name} maxlength={FRAME_LIMITS.name} placeholder={$_("settings.cardFrames.namePlaceholder")} />
				</label>
				<label class="field">
					<span>HTML</span>
					<Textarea bind:value={draft.html} mono rows={8} autosize maxRows={16} maxlength={FRAME_LIMITS.html} spellcheck={false} aria-label="HTML" />
				</label>
				<label class="field">
					<span>CSS</span>
					<Textarea bind:value={draft.css} mono rows={8} autosize maxRows={16} maxlength={FRAME_LIMITS.css} spellcheck={false} aria-label="CSS" />
				</label>
				<div class="hint">
					<p>{$_("settings.cardFrames.placeholders")}</p>
					<code>{"{{text}} · {{speaker}} · {{caption}} · {{#speaker}}…{{/speaker}} · {{^caption}}…{{/caption}}"}</code>
					<p>{$_("settings.cardFrames.vars")}</p>
					<code>--card-bg · --card-text · --card-muted · --card-accent · --card-font · --card-size · --card-line · --card-width · --card-height</code>
					<p>{$_("settings.cardFrames.classes")}</p>
					<code>.card · .card-text · .has-speaker · .has-caption · .has-bg · .ratio-1-1</code>
					<p class="safety">{$_("settings.cardFrames.safety")}</p>
				</div>
			</div>
			<div class="preview">{#if preview}<img src={preview} alt={$_("textCard.previewAlt")} />{/if}</div>
		</div>
	{/if}
	{#snippet footer()}
		{#if draft && !isNew}
			<Button variant="ghost" onclick={() => draft && (draft = { ...draft, ...STARTER_FRAME })}>{$_("settings.cardFrames.reset")}</Button>
		{/if}
		<Button variant="ghost" onclick={() => (draft = null)}>{$_("common.cancel")}</Button>
		<Button variant="primary" onclick={save}>{$_("common.save")}</Button>
	{/snippet}
</Dialog>

<style>
	.actions {
		display: flex;
		gap: var(--space-1);
	}
	.add {
		padding: var(--space-3) 0;
	}
	.layout {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: var(--space-4);
		align-items: start;
	}
	.fields {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		min-width: 0;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.hint {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.hint p {
		margin: var(--space-2) 0 var(--space-1);
	}
	.hint code {
		display: block;
		word-break: break-all;
		color: var(--text);
	}
	.preview {
		position: sticky;
		top: 0;
		display: grid;
		place-items: center;
		aspect-ratio: 1;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		overflow: hidden;
	}
	.preview img {
		display: block;
		max-width: 100%;
		max-height: 100%;
	}
	@media (max-width: 720px) {
		.layout {
			grid-template-columns: 1fr;
		}
		.preview {
			position: static;
			order: -1;
		}
	}
</style>
