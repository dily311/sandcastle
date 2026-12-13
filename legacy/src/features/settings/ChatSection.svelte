<script lang="ts">
	import { isChatProfile } from "$features/settings/providers";
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Upload } from "@lucide/svelte";
	import { Avatar, Button, Input, Select, Switch } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { pickFiles } from "$shared/ipc/dialog";
	import { theme } from "$app/theme.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { library } from "$features/character/library.svelte";
	import Section from "./Section.svelte";
	import Fold from "./Fold.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import ModelPicker from "./ModelPicker.svelte";
	import PromptSlotEditor from "./PromptSlotEditor.svelte";
	import CardFramesGroup from "./CardFramesGroup.svelte";
	import ParticleGroup from "./ParticleGroup.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import TypingIndicator from "$features/character/TypingIndicator.svelte";
	import type { AvatarFrameShape, MessageStyle, TypingIndicator_Serialize as TypingSetting, TypingStyle } from "$ipc/bindings";
	import ProfilePicker, { type ProfileOption } from "$/shared/ui/ProfilePicker.svelte";

	let defaultPersona = $state<string>("");

	onMount(async () => {
		await Promise.all([appSetting.load(), library.loaded ? null : library.load()]);
		const conv = await call(commands.getConvSettings(), { source: "settings", silent: true }).catch(() => null);
		library.defaultPersonaId = conv?.defaultPersonaId ?? null;
		defaultPersona = library.defaultPersonaId ?? "default";
	});

	const s = $derived(appSetting.value);
	const apiOptions = $derived([{ value: "", label: $_("settings.chatSec.notSelected") }, ...library.apis.filter(isChatProfile).map((a) => ({ value: a.id, label: a.model ? `${a.name} · ${a.model}` : `${a.name} (${a.provider})` }))]);
	const selectedApi = $derived(library.apis.find((a) => isChatProfile(a) && a.id === (s?.selectedApiProfile ?? "")));
	const presetOptions = $derived(library.presets.map((p) => ({ value: p.id, label: p.name })));
	const personaOptions = $derived<ProfileOption[]>(library.personas.map((p) => ({ id: p.id, name: p.name, display: p.alias, avatar: p.avatar, avatarFit: p.avatarFit, color: p.color, description: p.description })));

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
			<Row label={$_("settings.chatSec.allowExternalMedia")} desc={$_("settings.chatSec.allowExternalMediaDesc")} nowrap>
				<Switch checked={s.allowExternalMedia} label={$_("settings.chatSec.allowExternalMedia")} hideLabel onchange={(v) => appSetting.update({ allowExternalMedia: v })} />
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
			{#if theme.setting.chat?.showAvatars ?? true}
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
			{/if}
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

		<Group>
			<Fold summary={$_("settings.chatSec.multiCharGroup")}>
				<PromptSlotEditor key="multiChar" desc={$_("settings.more.multiCharPromptDesc")} vars={"{{names}} · {{char_emotions}} · {{multi_char}}"} />
			</Fold>
			{#if plugins.on("status")}
				<Fold summary={$_("settings.chatSec.varsGroup")}>
					<PromptSlotEditor key="vars" desc={$_("settings.more.varsPromptDesc")} vars={"{{var_list}} · {{vars}}"} />
				</Fold>
			{/if}
		</Group>

		{#if plugins.on("cardframe")}
			<CardFramesGroup />
		{/if}
		{#if plugins.on("particles")}
			<ParticleGroup />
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
</style>
