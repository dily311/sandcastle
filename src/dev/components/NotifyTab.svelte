<script lang="ts">
	import type { NotifySoundModeV1 } from "$/lib/bindings";
	import type { NotifyStore } from "$/dev/notifyStore.svelte";

	let {
		notify,
		disabled = false,
	}: {
		notify: NotifyStore;
		disabled?: boolean;
	} = $props();

	let enabled = $state(true);
	let disguiseMode = $state(false);
	let disguiseTitle = $state("");
	let disguiseBody = $state("");
	let disguiseIconPath = $state("");
	let soundMode = $state<NotifySoundModeV1>("default");
	let language = $state("ko");

	let kindReply = $state(true);
	let kindProactive = $state(true);
	let kindTask = $state(true);
	let kindFailure = $state(true);
	let kindSync = $state(true);

	let quietEnabled = $state(false);
	let quietStart = $state("23:00");
	let quietEnd = $state("07:00");

	let sampleCharacter = $state("Yuna");
	let sampleMessage = $state("오늘 저녁에 잠깐 시간 돼?");
	let sampleAvatarPath = $state("");

	$effect(() => {
		const s = notify.settings;
		if (!s) return;
		enabled = s.enabled;
		disguiseMode = s.disguiseMode;
		disguiseTitle = s.disguiseTitle;
		disguiseBody = s.disguiseBody;
		disguiseIconPath = s.disguiseIconPath ?? "";
		soundMode = s.soundMode;
		language = s.language;
		kindReply = s.kinds.reply;
		kindProactive = s.kinds.proactive;
		kindTask = s.kinds.task;
		kindFailure = s.kinds.failure;
		kindSync = s.kinds.sync;
		quietEnabled = s.quietHours.enabled;
		quietStart = s.quietHours.start;
		quietEnd = s.quietHours.end;
	});

	async function handleSave(e: SubmitEvent) {
		e.preventDefault();
		await notify.saveSettings({
			enabled,
			disguiseMode,
			disguiseTitle,
			disguiseBody,
			disguiseIconPath: disguiseIconPath.trim() || null,
			soundMode,
			language,
			kinds: {
				reply: kindReply,
				proactive: kindProactive,
				task: kindTask,
				failure: kindFailure,
				sync: kindSync,
			},
			quietHours: {
				enabled: quietEnabled,
				start: quietStart,
				end: quietEnd,
			},
		});
	}

	async function handleSendTest(disguiseModeOverride: boolean | null) {
		await notify.sendTest({
			characterName: sampleCharacter.trim() || null,
			sampleMessage: sampleMessage.trim() || null,
			characterAvatarPath: sampleAvatarPath.trim() || null,
			storyId: null,
			channel: null,
			disguiseModeOverride,
		});
	}
</script>

<div class="tab-grid">
	<section>
		<header>
			<h2>Notifications & Disguise Mode <small>일코모드</small></h2>
			<div class="row">
				<button type="button" disabled={disabled || notify.busy} onclick={() => notify.loadSettings()}>Load Settings</button>
				<button type="button" disabled={disabled || notify.busy} onclick={() => notify.requestPermission()}>Request Permission</button>
			</div>
		</header>
		{#if notify.error}<p role="alert" class="error">{notify.error}</p>{/if}
		{#if notify.notice}<p role="status">{notify.notice}</p>{/if}
		{#if notify.permission}
			<div class="row perm-row">
				<span class="badge" data-state={notify.permission.granted ? "ok" : "warn"}>
					{notify.permission.granted ? "granted" : "denied"}
				</span>
				<small>platform: <code>{notify.permission.platform}</code></small>
			</div>
		{/if}
	</section>

	<div class="two-col">
		<section>
			<header><h2>Settings</h2></header>
			<form class="stack" onsubmit={handleSave}>
				<div class="row">
					<label class="check">
						<input type="checkbox" bind:checked={enabled} {disabled} />
						Notifications enabled
					</label>
					<label class="check disguise-toggle">
						<input type="checkbox" bind:checked={disguiseMode} {disabled} />
						<strong>Disguise Mode (일코모드)</strong>
					</label>
				</div>

				<label class="field">
					Disguise title
					<input aria-label="Disguise title" bind:value={disguiseTitle} placeholder="Blank uses neutral default" {disabled} />
				</label>
				<label class="field">
					Disguise body
					<input aria-label="Disguise body" bind:value={disguiseBody} placeholder="Blank uses neutral default" {disabled} />
				</label>
				<label class="field">
					Disguise icon path (optional)
					<input aria-label="Disguise icon path" bind:value={disguiseIconPath} placeholder="Local image path" {disabled} />
				</label>

				<div class="row">
					<label class="field compact">
						Sound mode
						<select aria-label="Sound mode" bind:value={soundMode} {disabled}>
							<option value="default">default</option>
							<option value="mute">mute</option>
						</select>
					</label>
					<label class="field compact">
						Language
						<select aria-label="Language" bind:value={language} {disabled}>
							<option value="ko">ko</option>
							<option value="en">en</option>
						</select>
					</label>
				</div>

				<div class="divider"></div>
				<small>Notification kinds</small>
				<div class="row">
					<label class="check"><input type="checkbox" bind:checked={kindReply} {disabled} /> reply</label>
					<label class="check"><input type="checkbox" bind:checked={kindProactive} {disabled} /> proactive</label>
					<label class="check"><input type="checkbox" bind:checked={kindTask} {disabled} /> task</label>
					<label class="check"><input type="checkbox" bind:checked={kindFailure} {disabled} /> failure</label>
					<label class="check"><input type="checkbox" bind:checked={kindSync} {disabled} /> sync</label>
				</div>

				<div class="divider"></div>
				<div class="row">
					<label class="check">
						<input type="checkbox" bind:checked={quietEnabled} {disabled} />
						Quiet hours
					</label>
					<label class="field compact">
						Start
						<input aria-label="Quiet hours start" type="time" bind:value={quietStart} {disabled} />
					</label>
					<label class="field compact">
						End
						<input aria-label="Quiet hours end" type="time" bind:value={quietEnd} {disabled} />
					</label>
				</div>

				<div class="row">
					<button type="submit" disabled={disabled || notify.busy}>Save Settings</button>
				</div>
			</form>
		</section>

		<section>
			<header><h2>Test Dispatch & Preview</h2></header>
			<div class="stack">
				<label class="field">
					Sample character name
					<input aria-label="Sample character name" bind:value={sampleCharacter} {disabled} />
				</label>
				<label class="field">
					Sample message
					<input aria-label="Sample message" bind:value={sampleMessage} {disabled} />
				</label>
				<label class="field">
					Sample avatar path (optional)
					<input aria-label="Sample avatar path" bind:value={sampleAvatarPath} placeholder="Local image path" {disabled} />
				</label>

				<div class="row">
					<button type="button" disabled={disabled || notify.busy} onclick={() => handleSendTest(false)}>Send Test (Normal)</button>
					<button type="button" disabled={disabled || notify.busy} onclick={() => handleSendTest(true)}>Send Test (Disguise ON)</button>
					<button type="button" disabled={disabled || notify.busy} onclick={() => handleSendTest(null)}>Send Test (Current Settings)</button>
				</div>

				{#if notify.lastPreview}
					<dl class="preview-box" aria-label="Notification preview result">
						<dt>title</dt><dd>{notify.lastPreview.title}</dd>
						<dt>body</dt><dd>{notify.lastPreview.body}</dd>
						<dt>disguised</dt><dd>{String(notify.lastPreview.disguised)}</dd>
						<dt>circleIcon</dt><dd>{String(notify.lastPreview.circleIcon)}</dd>
						<dt>silent</dt><dd>{String(notify.lastPreview.silent)}</dd>
						<dt>dispatched</dt><dd>{String(notify.lastPreview.dispatched)}</dd>
						<dt>platform</dt><dd>{notify.lastPreview.platform}</dd>
						{#if notify.lastPreview.iconPath}
							<dt>iconPath</dt><dd>{notify.lastPreview.iconPath}</dd>
						{/if}
					</dl>
				{:else}
					<small>No test notification sent yet.</small>
				{/if}
			</div>
		</section>
	</div>
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	.stack { display: grid; gap: 8px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small, dt { font-size: 12px; color: #a4afc4; }
	.perm-row { margin-top: 6px; }
	.field { display: grid; gap: 3px; flex: 1; min-width: 140px; font-size: 12px; color: #a4afc4; }
	.field.compact { flex: 0 1 130px; min-width: 110px; }
	.check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: #a4afc4; }
	.disguise-toggle { color: #f6c474; }
	input:not([type="checkbox"]), select, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select { background: #12151d; min-width: 0; }
	input { accent-color: #91c1ff; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled, input:disabled, select:disabled { opacity: 0.5; }
	.badge { display: inline-block; padding: 2px 7px; border-radius: 5px; background: #2a303c; color: #a4afc4; font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
	.badge[data-state="ok"] { color: #70e0b5; background: #183630; }
	.badge[data-state="warn"] { color: #f6c474; background: #3b3018; }
	.divider { border-top: 1px solid #303542; margin: 4px 0; }
	.preview-box {
		margin: 4px 0 0;
		padding: 10px;
		background: #12151d;
		border: 1px solid #303542;
		border-radius: 6px;
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 4px 12px;
		font: 12px/1.5 ui-monospace, Consolas, monospace;
	}
	dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
	.error { color: #ff9c9c; margin: 4px 0; }
	p[role="status"] { color: #91c1ff; margin: 4px 0; }
	@media (max-width: 900px) {
		.two-col { grid-template-columns: 1fr; }
	}
</style>
