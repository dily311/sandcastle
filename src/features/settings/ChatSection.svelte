<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Upload } from "@lucide/svelte";
	import { Avatar, Button, Input, Select, Switch } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { pickFiles } from "$shared/ipc/dialog";
	import { layout } from "$app/layout.svelte";
	import { theme } from "$app/theme.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { library } from "$features/character/library.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import ModelPicker from "./ModelPicker.svelte";
	import PromptSlotEditor from "./PromptSlotEditor.svelte";
	import CardFramesGroup from "./CardFramesGroup.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import TypingIndicator from "$features/character/TypingIndicator.svelte";
	import type { AvatarFrameShape, DoneNotify_Serialize as NotifySetting, MessageStyle, NotifySoundMode, TypingIndicator_Serialize as TypingSetting, TypingStyle } from "$ipc/bindings";
	import ProfilePicker, { type ProfileOption } from "$/shared/ui/ProfilePicker.svelte";
	import { playNotifySound } from "$app/notifySound";

	let defaultPersona = $state<string>("");

	onMount(async () => {
		await Promise.all([appSetting.load(), library.loaded ? null : library.load()]);
		const conv = await call(commands.getConvSettings(), { source: "settings", silent: true }).catch(() => null);
		library.defaultPersonaId = conv?.defaultPersonaId ?? null;
		defaultPersona = library.defaultPersonaId ?? "default";
	});

	const s = $derived(appSetting.value);
	const apiOptions = $derived([{ value: "", label: $_("settings.chatSec.notSelected") }, ...library.apis.map((a) => ({ value: a.id, label: a.model ? `${a.name} · ${a.model}` : `${a.name} (${a.provider})` }))]);
	const selectedApi = $derived(library.apis.find((a) => a.id === (s?.selectedApiProfile ?? "")));
	const presetOptions = $derived(library.presets.map((p) => ({ value: p.id, label: p.name })));
	const personaOptions = $derived<ProfileOption[]>(library.personas.map((p) => ({ id: p.id, name: p.name, display: p.alias, avatar: p.avatar, avatarFit: p.avatarFit, color: p.color, description: p.description })));

	// 끝나면 알림 (5-E-17·18, 1-J-5 기본 켜짐, 5-Q-1 일코모드): 일코모드 켜짐일 때만 제목·본문·아이콘 커스텀
	const notify = $derived<NotifySetting>({
		enabled: s?.doneNotify?.enabled ?? true,
		initializedOn: s?.doneNotify?.initializedOn ?? true,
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
		{ key: "reply", label: $_("settings.chatSec.notifyKindReply") },
		{ key: "task", label: $_("settings.chatSec.notifyKindTask") },
		{ key: "failure", label: $_("settings.chatSec.notifyKindFailure") },
		{ key: "sync", label: $_("settings.chatSec.notifyKindSync") },
	]);
	const notifySoundModes = $derived<{ value: NotifySoundMode; label: string }[]>([
		{ value: "default", label: $_("settings.chatSec.soundDefault") },
		{ value: "mute", label: $_("settings.chatSec.soundMute") },
		{ value: "custom", label: $_("settings.chatSec.soundCustom") },
	]);
	const soundFileName = $derived(notify.soundPath ? (notify.soundPath.split(/[\\/]/).pop() ?? notify.soundPath) : null);
	const setNotify = (patch: Partial<NotifySetting>) => appSetting.update({ doneNotify: { ...notify, initializedOn: true, ...patch } });
	async function toggleNotify(on: boolean) {
		if (on) void call(commands.requestNotifyPermission(), { source: "settings", silent: true }).catch(() => false);
		await setNotify({ enabled: on, initializedOn: true });
	}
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

	// 타이핑 표시 (5-E-17-1)
	const typing = $derived<TypingSetting>({ style: s?.typing?.style ?? "blink", text: s?.typing?.text ?? "", image: s?.typing?.image ?? null });
	const typingStyles = $derived<{ value: TypingStyle; label: string }[]>([
		{ value: "blink", label: $_("settings.chatSec.styleBlink") },
		{ value: "bounce", label: $_("settings.chatSec.styleBounce") },
		{ value: "none", label: $_("settings.chatSec.styleNone") },
		{ value: "image", label: $_("settings.chatSec.styleImage") },
	]);
	async function pickTypingImage() {
		const [p] = await pickFiles([{ name: $_("settings.more.picFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], false);
		if (p) appSetting.value = await call(commands.setTypingImage(p), { source: "settings" });
	}
	async function clearTypingImage() {
		appSetting.value = await call(commands.setTypingImage(null), { source: "settings" });
	}
	const setTyping = (patch: Partial<TypingSetting>) => appSetting.update({ typing: { ...typing, ...patch } });

	async function setPersona(id: string) {
		defaultPersona = id;
		await library.setDefaultPersona(id);
	}

	const MESSAGE_STYLE_OPTIONS = $derived<{ value: MessageStyle; label: string }[]>([
		{ value: "document", label: $_("settings.themeSec.styleDocument") },
		{ value: "bubble", label: $_("settings.themeSec.styleBubble") },
		{ value: "messenger", label: $_("settings.themeSec.styleMessenger") },
	]);
	const FRAME_OPTIONS = $derived<{ value: AvatarFrameShape; label: string }[]>([
		{ value: "none", label: $_("settings.themeSec.frameNone") },
		{ value: "rect", label: $_("settings.themeSec.frameRect") },
		{ value: "square", label: $_("settings.themeSec.frameSquare") },
		{ value: "circle", label: $_("settings.themeSec.frameCircle") },
		{ value: "custom", label: $_("settings.themeSec.frameCustom") },
	]);
	async function uploadFrame(target: "char" | "user") {
		const [p] = await pickFiles([{ name: $_("settings.more.picFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif", "svg"] }], false);
		if (p) await theme.uploadAvatarFrame(target, p);
	}
</script>

<Section title={$_("settings.chatSec.title")} lead={$_("settings.chatSec.lead")}>
	{#if s}
		<Group>
			<Row label={$_("settings.chatSec.sendOnEnter")} desc={$_("settings.chatSec.sendOnEnterDesc")} nowrap>
				<Switch checked={s.sendOnEnter} label={$_("settings.chatSec.sendOnEnter")} hideLabel onchange={(v) => appSetting.update({ sendOnEnter: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.themeSec.chatDisplayGroup")}>
			<Row label={$_("settings.themeSec.messageStyle")} desc={$_("settings.themeSec.messageStyleDesc")}>
				<Select
					value={theme.setting.chat?.messageStyle ?? "document"}
					options={MESSAGE_STYLE_OPTIONS}
					aria-label={$_("settings.themeSec.messageStyle")}
					onchange={(e) => theme.updateChat({ messageStyle: e.currentTarget.value as MessageStyle })}
				/>
			</Row>
			<Row label={$_("settings.themeSec.showTimestamps")} desc={$_("settings.themeSec.showTimestampsDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showTimestamps ?? true} label={$_("settings.themeSec.showTimestamps")} hideLabel onchange={(v) => theme.updateChat({ showTimestamps: v })} />
			</Row>
			<Row label={$_("settings.themeSec.showModelName")} desc={$_("settings.themeSec.showModelNameDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showModelName ?? false} label={$_("settings.themeSec.showModelName")} hideLabel onchange={(v) => theme.updateChat({ showModelName: v })} />
			</Row>
			<Row label={$_("settings.themeSec.showTokens")} desc={$_("settings.themeSec.showTokensDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showTokens ?? false} label={$_("settings.themeSec.showTokens")} hideLabel onchange={(v) => theme.updateChat({ showTokens: v })} />
			</Row>
			<Row label={$_("settings.themeSec.showAvatars")} desc={$_("settings.themeSec.showAvatarsDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showAvatars ?? true} label={$_("settings.themeSec.showAvatars")} hideLabel onchange={(v) => theme.updateChat({ showAvatars: v })} />
			</Row>
			<Row label={$_("settings.themeSec.charFrame")} desc={$_("settings.themeSec.charFrameDesc")}>
				<div class="frame-ctrl">
					{#if (theme.setting.chat?.charAvatarFrame ?? "circle") !== "none"}
						<Avatar
							name="C"
							size={28}
							shape={(theme.setting.chat?.charAvatarFrame ?? "circle") as Exclude<AvatarFrameShape, "none">}
							frameSrc={theme.setting.chat?.charAvatarFrame === "custom" ? fileSrc(theme.setting.chat?.charAvatarFrameImage) : null}
						/>
					{/if}
					<Select
						value={theme.setting.chat?.charAvatarFrame ?? "circle"}
						options={FRAME_OPTIONS}
						aria-label={$_("settings.themeSec.charFrame")}
						onchange={(e) => theme.updateChat({ charAvatarFrame: e.currentTarget.value as AvatarFrameShape })}
					/>
					{#if theme.setting.chat?.charAvatarFrame === "custom"}
						<Button size="sm" variant="secondary" onclick={() => uploadFrame("char")}>{#snippet icon()}<Upload />{/snippet}{theme.setting.chat?.charAvatarFrameImage ? $_("settings.themeSec.changeFrame") : $_("settings.themeSec.uploadFrame")}</Button>
					{/if}
				</div>
			</Row>
			<Row label={$_("settings.themeSec.userFrame")} desc={$_("settings.themeSec.userFrameDesc")}>
				<div class="frame-ctrl">
					{#if (theme.setting.chat?.userAvatarFrame ?? "circle") !== "none"}
						<Avatar
							name="U"
							size={28}
							shape={(theme.setting.chat?.userAvatarFrame ?? "circle") as Exclude<AvatarFrameShape, "none">}
							frameSrc={theme.setting.chat?.userAvatarFrame === "custom" ? fileSrc(theme.setting.chat?.userAvatarFrameImage) : null}
						/>
					{/if}
					<Select
						value={theme.setting.chat?.userAvatarFrame ?? "circle"}
						options={FRAME_OPTIONS}
						aria-label={$_("settings.themeSec.userFrame")}
						onchange={(e) => theme.updateChat({ userAvatarFrame: e.currentTarget.value as AvatarFrameShape })}
					/>
					{#if theme.setting.chat?.userAvatarFrame === "custom"}
						<Button size="sm" variant="secondary" onclick={() => uploadFrame("user")}>{#snippet icon()}<Upload />{/snippet}{theme.setting.chat?.userAvatarFrameImage ? $_("settings.themeSec.changeFrame") : $_("settings.themeSec.uploadFrame")}</Button>
					{/if}
				</div>
			</Row>
			<Row label={$_("settings.themeSec.multiCharAvatars")} desc={$_("settings.themeSec.multiCharAvatarsDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showMultiCharAvatars ?? false} label={$_("settings.themeSec.multiCharAvatars")} hideLabel onchange={(v) => theme.updateChat({ showMultiCharAvatars: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.chatSec.typingGroup")}>
			<Row label={$_("settings.chatSec.typingStyle")}>
				<div class="typing-row">
					<span class="typing-preview"><TypingIndicator style={typing.style} text={typing.text} image={typing.image} name="Elian" /></span>
					<Select value={typing.style} options={typingStyles} aria-label={$_("settings.chatSec.typingStyle")} onchange={(e) => setTyping({ style: e.currentTarget.value as TypingStyle })} />
				</div>
			</Row>
			{#if typing.style === "image"}
				<Row label={$_("settings.chatSec.typingImage")}>
					<Button size="sm" variant="secondary" onclick={pickTypingImage}>{typing.image ? $_("settings.chatSec.change") : $_("settings.chatSec.choose")}</Button>
					{#if typing.image}<Button size="sm" variant="ghost" onclick={clearTypingImage}>{$_("settings.chatSec.remove")}</Button>{/if}
				</Row>
			{/if}
			<Row label={$_("settings.chatSec.typingText")}>
				<Input value={typing.text} placeholder={"{{char}} ..."} maxlength={60} aria-label={$_("settings.chatSec.typingText")} onchange={(e) => setTyping({ text: e.currentTarget.value })} />
			</Row>
		</Group>

		<Group title={$_("settings.chatSec.notifyGroup")}>
			<Row label={$_("settings.chatSec.notifyEnabled")} desc={$_("settings.chatSec.notifyEnabledDesc")} nowrap>
				<Switch checked={notify.enabled} label={$_("settings.chatSec.notifyEnabled")} hideLabel onchange={(v) => void toggleNotify(v)} />
			</Row>
			{#if notify.enabled}
				<Row label={$_("settings.chatSec.notifyDisguise")} desc={$_("settings.chatSec.notifyDisguiseDesc")} nowrap>
					<Switch checked={notify.disguiseMode} label={$_("settings.chatSec.notifyDisguise")} hideLabel onchange={(v) => setNotify({ disguiseMode: v })} />
				</Row>
				{#if notify.disguiseMode}
					<Row label={$_("settings.chatSec.notifyTitle")}>
						<Input value={notify.title} placeholder={$_("settings.chatSec.notifyTitlePlaceholder")} maxlength={80} aria-label={$_("settings.chatSec.notifyTitle")} onchange={(e) => setNotify({ title: e.currentTarget.value })} />
					</Row>
					<Row label={$_("settings.chatSec.notifyBody")}>
						<Input value={notify.disguiseBody} placeholder={$_("settings.chatSec.notifyBodyPlaceholder")} maxlength={160} aria-label={$_("settings.chatSec.notifyBody")} onchange={(e) => setNotify({ disguiseBody: e.currentTarget.value })} />
					</Row>
					{#if !layout.mobile}
						<Row label={$_("settings.chatSec.notifyIcon")}>
							<div class="icon-row">
								{#if notify.icon}<img src={fileSrc(notify.icon)} alt={$_("settings.chatSec.notifyIcon")} />{/if}
								<Button size="sm" onclick={pickIcon}>{$_("settings.chatSec.pickImage")}</Button>
								{#if notify.icon}<Button size="sm" variant="ghost" onclick={() => setNotify({ icon: null })}>{$_("settings.chatSec.resetDefault")}</Button>{/if}
							</div>
						</Row>
					{/if}
				{/if}
				<Row label={$_("settings.chatSec.notifySound")}>
					<Select
						value={notify.soundMode}
						options={notifySoundModes}
						aria-label={$_("settings.chatSec.notifySound")}
						onchange={(e) => setNotify({ soundMode: e.currentTarget.value as NotifySoundMode })}
					/>
				</Row>
				{#if notify.soundMode === "custom"}
					<Row label={$_("settings.chatSec.soundFile")}>
						<div class="sound-row">
							{#if soundFileName}<span class="sound-name" title={soundFileName}>{soundFileName}</span>{/if}
							<Button size="sm" variant="secondary" onclick={pickNotifySound}>{notify.soundPath ? $_("settings.chatSec.change") : $_("settings.chatSec.choose")}</Button>
							{#if notify.soundPath}
								<Button size="sm" variant="ghost" onclick={() => notify.soundPath && playNotifySound(notify.soundPath, notify.soundVolume)}>{$_("settings.chatSec.preview")}</Button>
								<Button size="sm" variant="ghost" onclick={clearNotifySound}>{$_("settings.chatSec.remove")}</Button>
							{/if}
						</div>
					</Row>
					<Row label={$_("settings.chatSec.soundVolume")}>
						<div class="volume-row">
							<input
								type="range"
								min="0"
								max="1"
								step="0.05"
								value={notify.soundVolume ?? 0.8}
								aria-label={$_("settings.chatSec.soundVolume")}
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
				<Row label={$_("settings.chatSec.quietHours")} desc={$_("settings.chatSec.quietHoursDesc")} nowrap>
					<Switch checked={notify.quiet.enabled} label={$_("settings.chatSec.quietHours")} hideLabel onchange={(v) => setNotify({ quiet: { ...notify.quiet, enabled: v } })} />
				</Row>
				{#if notify.quiet.enabled}
					<Row label={$_("settings.chatSec.quietFrom")}>
						<div class="quiet-times">
							<Input type="time" value={notify.quiet.start} aria-label={$_("settings.chatSec.quietFrom")} onchange={(e) => setNotify({ quiet: { ...notify.quiet, start: e.currentTarget.value || "23:00" } })} />
							<span aria-hidden="true">~</span>
							<Input type="time" value={notify.quiet.end} aria-label={$_("settings.chatSec.quietTo")} onchange={(e) => setNotify({ quiet: { ...notify.quiet, end: e.currentTarget.value || "07:00" } })} />
						</div>
					</Row>
				{/if}
				<Row label={$_("settings.chatSec.test")}>
					<Button size="sm" variant="secondary" onclick={sendTestNotify}>{$_("settings.chatSec.testNotify")}</Button>
				</Row>
			{/if}
		</Group>

		<Group title={$_("settings.chatSec.defaultsGroup")}>
			<Row label="API" desc={$_("settings.chatSec.apiDesc")}>
				<Select
					value={s.selectedApiProfile ?? ""}
					options={apiOptions}
					aria-label="API"
					onchange={(e) => appSetting.update({ selectedApiProfile: e.currentTarget.value || null })}
				/>
			</Row>
			{#if selectedApi}
				<Row label={$_("settings.chatSec.model")} desc={$_("settings.chatSec.apiDesc")}>
					<ModelPicker
						profile={selectedApi}
						value={s.selectedModel ?? null}
						onchange={(m) => appSetting.update({ selectedModel: m })}
						effort={s.reasoningEffort ?? "auto"}
						oneffort={(e) => appSetting.update({ reasoningEffort: e === "auto" ? null : e })}
						label={$_("settings.chatSec.model")}
					/>
				</Row>
			{/if}
			<Row label={$_("settings.chatSec.preset")} desc={$_("settings.chatSec.presetDesc")}>
				<Select
					value={s.selectedPreset}
					options={presetOptions}
					placeholder={$_("settings.chatSec.noPresets")}
					aria-label={$_("settings.chatSec.preset")}
					onchange={(e) => appSetting.update({ selectedPreset: e.currentTarget.value })}
				/>
			</Row>
			<Row label={$_("settings.chatSec.persona")} desc={$_("settings.chatSec.personaDesc")}>
				<ProfilePicker label={$_("settings.chatSec.persona")} options={personaOptions} value={defaultPersona} onchange={(id) => void setPersona(id)} />
			</Row>
		</Group>

		<Group title={$_("settings.chatSec.multiCharGroup")}>
			<PromptSlotEditor key="multiChar" desc={$_("settings.more.multiCharPromptDesc")} vars={"{{names}} · {{char_emotions}} · {{multi_char}}"} />
		</Group>

		{#if plugins.on("status")}
			<Group title={$_("settings.chatSec.varsGroup")}>
				<PromptSlotEditor key="vars" desc={$_("settings.more.varsPromptDesc")} vars={"{{var_list}} · {{vars}}"} />
			</Group>
		{/if}

		{#if plugins.on("cardframe")}
			<CardFramesGroup />
		{/if}
	{/if}
</Section>

<style>
	.typing-row {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-width: 0;
		max-width: 100%;
	}
	.typing-row :global(.select),
	.frame-ctrl :global(.select) {
		min-width: 130px;
		flex: 1 1 auto;
	}
	.frame-ctrl :global(.btn) {
		flex: none;
	}
	.frame-ctrl {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: nowrap;
		min-width: 0;
		max-width: 100%;
	}
	.frame-ctrl :global(.avatar) {
		flex: none;
	}
	.typing-preview {
		flex-shrink: 0;
		white-space: nowrap;
	}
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
