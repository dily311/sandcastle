<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Upload } from "@lucide/svelte";
	import { Avatar, Button, ImageLibraryDialog, Input, ProfilePicker, Select, Switch, type AvatarFrameShape, type ProfileOption } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { pickFiles } from "$shared/ipc/dialog";
	import { dropPaths, extOf, isImageAvif } from "$/app/drop.svelte";
	import { theme } from "$/app/theme.svelte";
	import { appSetting, readTypingSetting, type TypingSetting, type TypingStyle } from "$shared/stores/appSetting.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { library } from "$/features/character/library.svelte";
	import { fillNames } from "$/features/character/format";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	type MessageStyle = "document" | "bubble" | "messenger";

	let defaultPersona = $state<string>("");
	let framePickerTarget = $state<"char" | "user" | null>(null);

	onMount(async () => {
		await Promise.all([appSetting.load(), library.loaded ? null : library.load()]);
		const conv = await call(commands.getConvSettings(), { source: "settings", silent: true }).catch(() => null);
		library.defaultPersonaId = conv && !Array.isArray(conv) ? (conv.defaultPersonaId ?? null) : null;
		defaultPersona = library.defaultPersonaId ?? library.personas[0]?.id ?? "";
	});

	const s = $derived(appSetting.value);
	const apiOptions = $derived([
		{ value: "", label: $_("settings.chatSec.notSelected") },
		...library.apis.map((a) => ({
			value: a.id,
			label: a.model ? `${a.name} · ${a.model}` : `${a.name} (${a.provider})`,
		})),
	]);
	const presetOptions = $derived(library.presets.map((p) => ({ value: p.id, label: p.name })));
	const personaOptions = $derived<ProfileOption[]>(
		library.personas.map((p) => ({
			id: p.id,
			name: p.name,
			display: p.alias,
			avatar: p.avatar,
			avatarFit: p.avatarFit,
			color: p.color,
			description: p.description,
		})),
	);

	const typing = $derived<TypingSetting>(readTypingSetting(s?.typing));
	const typingPreviewLabel = $derived(fillNames(typing.text, { char: "Elian" }).trim());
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
	$effect(() => {
		if (typing.style !== "image") return;
		return dropPaths({
			priority: 1,
			label: $_("settings.chatSec.dropTypingLabel"),
			hint: $_("settings.chatSec.dropTypingHint"),
			accept: isImageAvif,
			multiple: false,
			onpaths: async ([p]) => {
				if (p) appSetting.value = await call(commands.setTypingImage(p), { source: "settings" });
			},
		});
	});
	async function clearTypingImage() {
		appSetting.value = await call(commands.setTypingImage(null), { source: "settings" });
	}
	const setTyping = (patch: Partial<TypingSetting>) => void appSetting.update({ typing: { ...typing, ...patch } });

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

	async function pickFrameFromLibrary(path: string | null) {
		if (!framePickerTarget) return;
		if (framePickerTarget === "char") await theme.updateChat({ charAvatarFrameImage: path });
		else await theme.updateChat({ userAvatarFrameImage: path });
		framePickerTarget = null;
	}
	async function uploadFramePath(p: string) {
		const added = await call(commands.importGalleryImages([p]), { source: "theme" });
		const savedPath = added[0]?.path ?? p;
		await pickFrameFromLibrary(savedPath);
	}
	async function uploadFrameFile() {
		const target = framePickerTarget;
		if (!target) return;
		const [p] = await pickFiles([{ name: $_("settings.more.picFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif", "svg"] }], false);
		if (!p) return;
		await uploadFramePath(p);
	}
	$effect(() => {
		if (!framePickerTarget) return;
		return dropPaths({
			priority: 20,
			label: $_("settings.chatSec.dropFrameLabel"),
			hint: $_("settings.chatSec.dropFrameHint"),
			accept: (f) => isImageAvif(f) || extOf(f) === "svg",
			multiple: false,
			onpaths: async ([p]) => {
				if (p) await uploadFramePath(p);
			},
		});
	});
</script>

<Section title={$_("settings.chatSec.title")} lead={$_("settings.chatSec.lead")}>
	{#if s}
		<Group>
			<Row label={$_("settings.chatSec.sendOnEnter")} desc={$_("settings.chatSec.sendOnEnterDesc")} nowrap>
				<Switch checked={s.sendOnEnter} label={$_("settings.chatSec.sendOnEnter")} hideLabel onchange={(v) => void appSetting.update({ sendOnEnter: v })} />
			</Row>
			<Row label={$_("settings.chatSec.allowExternalMedia")} desc={$_("settings.chatSec.allowExternalMediaDesc")} nowrap>
				<Switch checked={s.allowExternalMedia} label={$_("settings.chatSec.allowExternalMedia")} hideLabel onchange={(v) => void appSetting.update({ allowExternalMedia: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.themeSec.chatDisplayGroup")}>
			<Row label={$_("settings.themeSec.messageStyle")} desc={$_("settings.themeSec.messageStyleDesc")}>
				<Select
					value={(theme.setting.chat?.messageStyle ?? "document") as MessageStyle}
					options={MESSAGE_STYLE_OPTIONS}
					aria-label={$_("settings.themeSec.messageStyle")}
					onchange={(e) => void theme.updateChat({ messageStyle: e.currentTarget.value as MessageStyle })}
				/>
			</Row>
			<Row label={$_("settings.themeSec.showTimestamps")} desc={$_("settings.themeSec.showTimestampsDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showTimestamps ?? true} label={$_("settings.themeSec.showTimestamps")} hideLabel onchange={(v) => void theme.updateChat({ showTimestamps: v })} />
			</Row>
			<Row label={$_("settings.themeSec.showModelName")} desc={$_("settings.themeSec.showModelNameDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showModelName ?? false} label={$_("settings.themeSec.showModelName")} hideLabel onchange={(v) => void theme.updateChat({ showModelName: v })} />
			</Row>
			<Row label={$_("settings.themeSec.showTokens")} desc={$_("settings.themeSec.showTokensDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showTokens ?? false} label={$_("settings.themeSec.showTokens")} hideLabel onchange={(v) => void theme.updateChat({ showTokens: v })} />
			</Row>
			<Row label={$_("settings.themeSec.showAvatars")} desc={$_("settings.themeSec.showAvatarsDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showAvatars ?? true} label={$_("settings.themeSec.showAvatars")} hideLabel onchange={(v) => void theme.updateChat({ showAvatars: v })} />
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
							value={(theme.setting.chat?.charAvatarFrame ?? "circle") as AvatarFrameShape}
							options={FRAME_OPTIONS}
							aria-label={$_("settings.themeSec.charFrame")}
							onchange={(e) => void theme.updateChat({ charAvatarFrame: e.currentTarget.value as AvatarFrameShape })}
						/>
						{#if theme.setting.chat?.charAvatarFrame === "custom"}
							<Button size="sm" variant="secondary" onclick={() => (framePickerTarget = "char")}>{#snippet icon()}<Upload />{/snippet}{theme.setting.chat?.charAvatarFrameImage ? $_("settings.themeSec.changeFrame") : $_("settings.themeSec.uploadFrame")}</Button>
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
							value={(theme.setting.chat?.userAvatarFrame ?? "circle") as AvatarFrameShape}
							options={FRAME_OPTIONS}
							aria-label={$_("settings.themeSec.userFrame")}
							onchange={(e) => void theme.updateChat({ userAvatarFrame: e.currentTarget.value as AvatarFrameShape })}
						/>
						{#if theme.setting.chat?.userAvatarFrame === "custom"}
							<Button size="sm" variant="secondary" onclick={() => (framePickerTarget = "user")}>{#snippet icon()}<Upload />{/snippet}{theme.setting.chat?.userAvatarFrameImage ? $_("settings.themeSec.changeFrame") : $_("settings.themeSec.uploadFrame")}</Button>
						{/if}
					</div>
				</Row>
			{/if}
			<Row label={$_("settings.themeSec.multiCharAvatars")} desc={$_("settings.themeSec.multiCharAvatarsDesc")} nowrap>
				<Switch checked={theme.setting.chat?.showMultiCharAvatars ?? false} label={$_("settings.themeSec.multiCharAvatars")} hideLabel onchange={(v) => void theme.updateChat({ showMultiCharAvatars: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.chatSec.typingGroup")}>
			<Row label={$_("settings.chatSec.typingStyle")}>
				<div class="typing-row">
					<span class="typing-preview">
						{#if typing.style !== "none" || typingPreviewLabel}
							<span class="sc-typing" data-style={typing.style === "image" && !typing.image ? "blink" : typing.style} role="status" aria-label={typingPreviewLabel || $_("scene.typingAria")}>
								{#if typing.style === "image" && typing.image}
									<img class="sc-typing-image" src={fileSrc(typing.image)} alt="" aria-hidden="true" />
								{:else if typing.style !== "none"}
									<span class="dots" aria-hidden="true"><span></span><span></span><span></span></span>
								{/if}
								{#if typingPreviewLabel}<span class="sc-typing-text">{typingPreviewLabel}</span>{/if}
							</span>
						{/if}
					</span>
					<Select value={typing.style} options={typingStyles} aria-label={$_("settings.chatSec.typingStyle")} onchange={(e) => setTyping({ style: e.currentTarget.value as TypingStyle })} />
				</div>
			</Row>
			{#if typing.style === "image"}
				<Row label={$_("settings.chatSec.typingImage")}>
					<Button size="sm" variant="secondary" onclick={() => void pickTypingImage()}>{typing.image ? $_("settings.chatSec.change") : $_("settings.chatSec.choose")}</Button>
					{#if typing.image}<Button size="sm" variant="ghost" onclick={() => void clearTypingImage()}>{$_("settings.chatSec.remove")}</Button>{/if}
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
					onchange={(e) => void appSetting.update({ selectedApiProfile: e.currentTarget.value || null })}
				/>
			</Row>
			<Row label={$_("settings.chatSec.preset")} desc={$_("settings.chatSec.presetDesc")}>
				<Select
					value={s.selectedPreset}
					options={presetOptions}
					placeholder={$_("settings.chatSec.noPresets")}
					aria-label={$_("settings.chatSec.preset")}
					onchange={(e) => void appSetting.update({ selectedPreset: e.currentTarget.value })}
				/>
			</Row>
			<Row label={$_("settings.chatSec.persona")} desc={$_("settings.chatSec.personaDesc")}>
				<ProfilePicker label={$_("settings.chatSec.persona")} options={personaOptions} value={defaultPersona} onchange={(id) => void setPersona(id)} />
			</Row>
		</Group>
	{/if}
</Section>

<ImageLibraryDialog
	open={framePickerTarget !== null}
	value={framePickerTarget === "char" ? (theme.setting.chat?.charAvatarFrameImage ?? null) : (theme.setting.chat?.userAvatarFrameImage ?? null)}
	allowNone
	onupload={() => void uploadFrameFile()}
	onpick={(p) => void pickFrameFromLibrary(p)}
	onclose={() => (framePickerTarget = null)}
/>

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
	.sc-typing {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--typing-color, var(--text-faint));
		font-size: var(--text-sm);
	}
	.sc-typing-image {
		display: block;
		height: var(--typing-image-size, 32px);
		max-width: 160px;
		object-fit: contain;
	}
	.dots {
		display: inline-flex;
		gap: 4px;
	}
	.dots span {
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: currentColor;
		animation: blink 1.2s infinite;
	}
	[data-style="bounce"] .dots span {
		animation-name: bounce;
		animation-duration: 0.9s;
	}
	.dots span:nth-child(2) {
		animation-delay: 0.2s;
	}
	.dots span:nth-child(3) {
		animation-delay: 0.4s;
	}
	@keyframes blink {
		50% {
			opacity: 0.2;
		}
	}
	@keyframes bounce {
		0%,
		60%,
		100% {
			transform: translateY(0);
		}
		30% {
			transform: translateY(-4px);
		}
	}
</style>
