<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Button, Input, Select, Switch } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { pickFiles } from "$shared/ipc/dialog";
	import { layout } from "$app/layout.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { playNotifySound } from "$app/notifySound";
	import { toasts } from "$shared/stores/toast.svelte";
	import type { DoneNotify_Serialize as NotifySetting, NotifySoundMode, ToastPosition } from "$ipc/bindings";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	// 알림은 대화만의 것이 아니라 따로 둔다: 앱 안 알림(토스트) 자리 + 앱이 가려졌을 때의 OS 알림
	onMount(() => appSetting.load());
	const s = $derived(appSetting.value);

	const toastPositions = $derived<{ value: ToastPosition; label: string }[]>([
		{ value: "top-center", label: $_("settings.notifySec.posTopCenter") },
		{ value: "top-left", label: $_("settings.notifySec.posTopLeft") },
		{ value: "top-right", label: $_("settings.notifySec.posTopRight") },
		{ value: "bottom-center", label: $_("settings.notifySec.posBottomCenter") },
		{ value: "bottom-left", label: $_("settings.notifySec.posBottomLeft") },
		{ value: "bottom-right", label: $_("settings.notifySec.posBottomRight") },
	]);
	async function setToastPosition(v: ToastPosition) {
		await appSetting.update({ toastPosition: v });
		// 바뀐 자리를 바로 보여 줌
		toasts.show({ tone: "info", message: $_("settings.notifySec.toastPosition"), log: false }, 1800);
	}

	// OS 알림 (5-E-17·18, 5-Q-1 일코모드): 늘 켜짐. 일코모드 켜짐일 때만 제목·본문·아이콘 커스텀
	const notify = $derived<NotifySetting>({
		disguiseMode: s?.doneNotify?.disguiseMode ?? false,
		title: s?.doneNotify?.title ?? "",
		disguiseBody: s?.doneNotify?.disguiseBody ?? "",
		icon: s?.doneNotify?.icon ?? null,
		soundMode: s?.doneNotify?.soundMode ?? "default",
		soundPath: s?.doneNotify?.soundPath ?? null,
		soundVolume: s?.doneNotify?.soundVolume ?? 0.8,
		kinds: s?.doneNotify?.kinds ?? { reply: true, task: true, failure: true, sync: true },
		quiet: s?.doneNotify?.quiet ?? { enabled: false, start: "23:00", end: "07:00" },
	});
	// 종류별 켬/끔 (5-C-5)
	const notifyKinds = $derived<{ key: keyof NotifySetting["kinds"]; label: string }[]>([
		{ key: "reply", label: $_("settings.notifySec.notifyKindReply") },
		{ key: "task", label: $_("settings.notifySec.notifyKindTask") },
		{ key: "failure", label: $_("settings.notifySec.notifyKindFailure") },
		{ key: "sync", label: $_("settings.notifySec.notifyKindSync") },
	]);
	const notifySoundModes = $derived<{ value: NotifySoundMode; label: string }[]>([
		{ value: "default", label: $_("settings.notifySec.soundDefault") },
		{ value: "mute", label: $_("settings.notifySec.soundMute") },
		{ value: "custom", label: $_("settings.notifySec.soundCustom") },
	]);
	const soundFileName = $derived(notify.soundPath ? (notify.soundPath.split(/[\\/]/).pop() ?? notify.soundPath) : null);
	const setNotify = (patch: Partial<NotifySetting>) => appSetting.update({ doneNotify: { ...notify, ...patch } });
	async function pickIcon() {
		const [p] = await pickFiles([{ name: $_("settings.more.imgFilter"), extensions: ["png", "jpg", "jpeg", "ico"] }], false);
		if (p) await setNotify({ icon: p });
	}
	async function pickNotifySound() {
		const [p] = await pickFiles([{ name: $_("settings.more.audioFilter"), extensions: ["mp3", "wav", "ogg", "m4a", "flac", "webm", "opus"] }], false);
		if (p) appSetting.value = await call(commands.setNotifySound(p), { source: "settings" });
	}
	async function clearNotifySound() {
		appSetting.value = await call(commands.setNotifySound(null), { source: "settings" });
	}
	async function sendTestNotify() {
		await call(commands.testNotify(), { source: "settings" });
	}
</script>

<Section title={$_("settings.notifySec.title")} lead={$_("settings.notifySec.lead")}>
	{#if s}
		<Group title={$_("settings.notifySec.toastGroup")}>
			<Row label={$_("settings.notifySec.toastPosition")} desc={$_("settings.notifySec.toastPositionDesc")}>
				<Select
					value={s.toastPosition ?? "top-center"}
					options={toastPositions}
					aria-label={$_("settings.notifySec.toastPosition")}
					onchange={(e) => void setToastPosition(e.currentTarget.value as ToastPosition)}
				/>
			</Row>
		</Group>

		<Group title={$_("settings.notifySec.osGroup")} help={$_("settings.notifySec.osGroupDesc")}>
			<Row label={$_("settings.notifySec.notifyDisguise")} desc={$_("settings.notifySec.notifyDisguiseDesc")} nowrap>
				<Switch checked={notify.disguiseMode} label={$_("settings.notifySec.notifyDisguise")} hideLabel onchange={(v) => setNotify({ disguiseMode: v })} />
			</Row>
			{#if notify.disguiseMode}
				<Row label={$_("settings.notifySec.notifyTitle")}>
					<Input value={notify.title} placeholder={$_("settings.notifySec.notifyTitlePlaceholder")} maxlength={80} aria-label={$_("settings.notifySec.notifyTitle")} onchange={(e) => setNotify({ title: e.currentTarget.value })} />
				</Row>
				<Row label={$_("settings.notifySec.notifyBody")}>
					<Input value={notify.disguiseBody} placeholder={$_("settings.notifySec.notifyBodyPlaceholder")} maxlength={160} aria-label={$_("settings.notifySec.notifyBody")} onchange={(e) => setNotify({ disguiseBody: e.currentTarget.value })} />
				</Row>
				{#if !layout.mobile}
					<Row label={$_("settings.notifySec.notifyIcon")}>
						<div class="icon-row">
							{#if notify.icon}<img src={fileSrc(notify.icon)} alt={$_("settings.notifySec.notifyIcon")} />{/if}
							<Button size="sm" onclick={pickIcon}>{$_("settings.notifySec.pickImage")}</Button>
							{#if notify.icon}<Button size="sm" variant="ghost" onclick={() => setNotify({ icon: null })}>{$_("settings.notifySec.resetDefault")}</Button>{/if}
						</div>
					</Row>
				{/if}
			{/if}
			<Row label={$_("settings.notifySec.notifySound")}>
				<Select
					value={notify.soundMode}
					options={notifySoundModes}
					aria-label={$_("settings.notifySec.notifySound")}
					onchange={(e) => setNotify({ soundMode: e.currentTarget.value as NotifySoundMode })}
				/>
			</Row>
			{#if notify.soundMode === "custom"}
				<Row label={$_("settings.notifySec.soundFile")}>
					<div class="sound-row">
						{#if soundFileName}<span class="sound-name" title={soundFileName}>{soundFileName}</span>{/if}
						<Button size="sm" variant="secondary" onclick={pickNotifySound}>{notify.soundPath ? $_("settings.notifySec.change") : $_("settings.notifySec.choose")}</Button>
						{#if notify.soundPath}
							<Button size="sm" variant="ghost" onclick={() => notify.soundPath && playNotifySound(notify.soundPath, notify.soundVolume)}>{$_("settings.notifySec.preview")}</Button>
							<Button size="sm" variant="ghost" onclick={clearNotifySound}>{$_("settings.notifySec.remove")}</Button>
						{/if}
					</div>
				</Row>
				<Row label={$_("settings.notifySec.soundVolume")}>
					<div class="volume-row">
						<input
							type="range"
							min="0"
							max="1"
							step="0.05"
							value={notify.soundVolume ?? 0.8}
							aria-label={$_("settings.notifySec.soundVolume")}
							onchange={(e) => setNotify({ soundVolume: Number(e.currentTarget.value) })}
						/>
						<span class="volume-val">{Math.round((notify.soundVolume ?? 0.8) * 100)}%</span>
					</div>
				</Row>
			{/if}
			<!-- 무엇을 알릴지 (5-C-5): 앱이 앞에 있으면 알리지 않는 것은 그대로 -->
			{#each notifyKinds as k (k.key)}
				<Row label={k.label} nowrap>
					<Switch checked={notify.kinds[k.key]} label={k.label} hideLabel onchange={(v) => setNotify({ kinds: { ...notify.kinds, [k.key]: v } })} />
				</Row>
			{/each}
			<Row label={$_("settings.notifySec.quietHours")} desc={$_("settings.notifySec.quietHoursDesc")} nowrap>
				<Switch checked={notify.quiet.enabled} label={$_("settings.notifySec.quietHours")} hideLabel onchange={(v) => setNotify({ quiet: { ...notify.quiet, enabled: v } })} />
			</Row>
			{#if notify.quiet.enabled}
				<Row label={$_("settings.notifySec.quietFrom")}>
					<div class="quiet-times">
						<Input type="time" value={notify.quiet.start} aria-label={$_("settings.notifySec.quietFrom")} onchange={(e) => setNotify({ quiet: { ...notify.quiet, start: e.currentTarget.value || "23:00" } })} />
						<span aria-hidden="true">~</span>
						<Input type="time" value={notify.quiet.end} aria-label={$_("settings.notifySec.quietTo")} onchange={(e) => setNotify({ quiet: { ...notify.quiet, end: e.currentTarget.value || "07:00" } })} />
					</div>
				</Row>
			{/if}
			<Row label={$_("settings.notifySec.test")}>
				<Button size="sm" variant="secondary" onclick={sendTestNotify}>{$_("settings.notifySec.testNotify")}</Button>
			</Row>
		</Group>
	{/if}
</Section>

<style>
	.icon-row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.icon-row img {
		width: 28px;
		height: 28px;
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	.sound-row {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.sound-name {
		max-width: 180px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.volume-row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.volume-row input[type="range"] {
		width: 140px;
		accent-color: var(--accent);
	}
	.volume-val {
		min-width: 36px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		text-align: right;
	}
	.quiet-times {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
</style>
