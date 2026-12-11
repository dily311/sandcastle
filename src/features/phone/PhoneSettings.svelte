<script lang="ts">
	import { _ } from "svelte-i18n";
	// 폰 내부에서는 화면·주인·배경·시각만 설정하고, 상세 옵션과 프롬프트는 설정 > 폰에서 관리한다.
	import { onMount } from "svelte";
	import { Button, HelpTip, Input, ProfilePicker, Segmented, Select, Switch, Textarea, type ProfileOption } from "$shared/ui";
	import BackgroundPicker from "$shared/ui/BackgroundPicker.svelte";
	import { library } from "$features/character/library.svelte";
	import PromptSlotEditor from "$features/settings/PromptSlotEditor.svelte";
	import { current, ensureLoaded, save } from "$features/settings/pluginSettingForm.svelte";
	import PhoneDefaults from "./PhoneDefaults.svelte";
	import PhoneDataSection from "./PhoneDataSection.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { theme } from "$app/theme.svelte";
	import { pickFiles } from "$shared/ipc/dialog";
	import { dropPaths, isImageAvif } from "$app/drop.svelte";
	import { phone, type Who } from "./phone.svelte";
	import { platform } from "@tauri-apps/plugin-os";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { nav } from "$app/nav.svelte";
	import type { PendingProactive } from "$ipc/bindings";

	let { compact = false }: { compact?: boolean } = $props();

	// 앱을 닫아도 선톡 받기 (기본 꺼짐). Android(5-A-6-6): 떠날 때 미리 써 두고 보일 시각에 예약 알림.
	// 데스크톱(5-A-9): 창을 닫으면 트레이에 남아 15분 확인이 계속 돌고 OS 알림으로 받음
	const android = (() => {
		try {
			return platform() === "android";
		} catch {
			return false;
		}
	})();
	let pending = $state<PendingProactive[]>([]);
	let notifyDenied = $state(false);
	$effect(() => {
		if (!android || !plug?.phone.proactive) return;
		void call(commands.getPendingProactive(), { source: "phone", silent: true }).then((p) => (pending = p));
	});
	async function setBackground(on: boolean) {
		save("phone", { proactiveBackground: on });
		if (on) notifyDenied = !(await call(commands.requestNotifyPermission(), { source: "phone", silent: true }).catch(() => false));
		else pending = [];
	}
	async function cancelPending() {
		await call(commands.cancelPendingProactive(), { source: "phone" });
		pending = [];
	}
	const clock = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
	const charName = (id: string | null | undefined) => library.characters.find((c) => c.id === id)?.name ?? "";

	let phonePrompt = $state("");
	onMount(async () => {
		ensureLoaded();
		await appSetting.load();
		phonePrompt = appSetting.value?.phoneModePrompt ?? "";
	});
	const s = $derived(appSetting.value);
	const plug = $derived(current());
	async function savePrompt() {
		await appSetting.update({ phoneModePrompt: phonePrompt });
		toasts.success($_("phoneExtra.savedToast"));
	}

	// 폰 주인: 페르소나(내 폰)와 캐릭터(그 캐릭터의 폰)를 한 목록에서
	const ownerOptions = $derived<ProfileOption[]>([
		...library.personas.map((p) => ({ id: `persona:${p.id}`, name: p.name, display: p.alias, avatar: p.avatar, avatarFit: p.avatarFit, color: p.color, description: p.description, group: $_("phoneExtra.ownerPersonaGroup") })),
		...library.characters.map((c) => ({ id: `character:${c.id}`, name: c.name, display: null, avatar: c.avatar, avatarFit: c.avatarFit, color: c.color, description: c.description, group: $_("phoneExtra.ownerCharGroup") })),
	]);
	const ownerValue = $derived(phone.prefs.owner ? `${phone.prefs.owner.kind}:${phone.prefs.owner.id}` : null);
	function pickOwner(id: string) {
		const [kind, ...rest] = id.split(":");
		void phone.switchOwner({ kind: kind as Who["kind"], id: rest.join(":") });
	}
	async function addWallpapers(paths: string[]) {
		if (!paths.length) return;
		await theme.addBackgrounds(paths, false);
		const last = theme.setting.backgrounds?.at(-1);
		if (last) phone.setWallpaper(last);
	}
	async function uploadWallpaper() {
		await addWallpapers(await pickFiles([{ name: $_("phoneExtra.imageFileLabel"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], true));
	}
	function nowDateStr() {
		const d = new Date();
		return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
	}
	function nowTimeStr() {
		const d = new Date();
		return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
	}
	function toggleCustomClock(v: boolean) {
		const date = plug?.phone.customDate || nowDateStr();
		const time = plug?.phone.customTime || nowTimeStr();
		void save("phone", { customDatetimeEnabled: v, customDate: date, customTime: time });
	}
	const clampInt = (v: string, min: number, max: number, fallback: number) => {
		const n = Math.round(Number(v));
		return Number.isFinite(n) && v.trim() !== "" ? Math.min(max, Math.max(min, n)) : fallback;
	};
	function resetClockToNow() {
		void save("phone", { customDate: nowDateStr(), customTime: nowTimeStr() });
	}
	$effect(() => dropPaths({ label: $_("phoneExtra.dropWallLabel"), hint: "PNG·JPG·WEBP·GIF·AVIF", accept: isImageAvif, onpaths: addWallpapers }));
</script>

<div class="phone-settings">
	<section>
		<div class="field">
			<span>{$_("phoneExtra.phoneOwnerLabel")}</span>
			<ProfilePicker label={$_("phoneExtra.changeOwnerAria")} options={ownerOptions} value={ownerValue} hint={phone.isCharacterPhone ? $_("phoneExtra.ownerHintChar") : $_("phoneExtra.ownerHintPersona")} onchange={pickOwner} />
		</div>
		<div class="field">
			<span>{$_("phoneExtra.displayLabel")}</span>
			<Segmented
				label={$_("phoneExtra.displayLabel")}
				value={phone.prefs.display}
				options={[
					{ value: "mockup", label: $_("phoneExtra.displayMockup") },
					{ value: "full", label: $_("phoneExtra.displayFull") },
				]}
				onchange={(v) => phone.setDisplay(v)}
			/>
		</div>
		<div class="field">
			<span>{$_("phoneExtra.wallLabel")} <small>{$_("phoneExtra.wallOwnerOnly")}</small></span>
			<BackgroundPicker label={$_("phoneExtra.wallAria")} value={phone.wallpaper} images={theme.setting.backgrounds ?? []} allowNone={false} onpick={(v) => v && phone.setWallpaper(v)} onupload={uploadWallpaper} />
		</div>
	</section>

	<PhoneDataSection />

	{#if plug}
		<section>
			<h4>{$_("phoneExtra.clockHeading")}</h4>
			<div class="row-toggle">
				<span>{$_("phoneExtra.customClockLabel")}</span>
				<Switch checked={!!plug.phone.customDatetimeEnabled} label={$_("phoneExtra.customClockAria")} hideLabel onchange={toggleCustomClock} />
			</div>
			{#if plug.phone.customDatetimeEnabled}
				<div class="dt-grid">
					<label class="field">
						<span>{$_("phoneExtra.dateLabel")}</span>
						<Input type="date" value={plug.phone.customDate || nowDateStr()} aria-label={$_("phoneExtra.dateAria")} onchange={(e) => save("phone", { customDate: e.currentTarget.value })} />
					</label>
					<label class="field">
						<span>{$_("phoneExtra.timeLabel")}</span>
						<Input type="time" value={plug.phone.customTime || nowTimeStr()} aria-label={$_("phoneExtra.timeAria")} onchange={(e) => save("phone", { customTime: e.currentTarget.value })} />
					</label>
				</div>
				<div class="end">
					<Button size="sm" variant="ghost" onclick={resetClockToNow}>{$_("phoneExtra.resetNowBtn")}</Button>
				</div>
			{/if}
			<p class="hint">
				{$_("phoneExtra.clockMacroHint")}
			</p>
		</section>

		<!-- 폰 API (M47-3): 폰 설정 앱(compact)에서도 보인다 -->
		<section>
			<h4>{$_("phoneExtra.apiHeading")}</h4>
			<PhoneDefaults />
		</section>

		{#if !compact}
		<!-- 선톡 (ADR-038 ②): 폰 옵션, 스케줄 기능 없이도 돈다. 답장 반응(늦게 오는 답·읽음·읽씹·이모지)은 늘 켜짐 -->
		<section>
			<h4>{$_("phoneSchedule.bgHeading")}</h4>
			<div class="row-toggle">
				<span>{$_("phoneSchedule.proactiveOption")}</span>
				<Switch checked={!!plug.phone.proactive} label={$_("phoneSchedule.proactiveOption")} hideLabel onchange={(v) => save("phone", { proactive: v })} />
			</div>
			<p class="hint">{$_("phoneSchedule.proactiveCost")}</p>
			{#if plug.phone.proactive}
				<div class="row-toggle">
					<span>{android ? $_("phoneSchedule.bgLabel") : $_("phoneSchedule.bgLabelDesktop")}</span>
					<Switch checked={!!plug.phone.proactiveBackground} label={android ? $_("phoneSchedule.bgLabel") : $_("phoneSchedule.bgLabelDesktop")} hideLabel onchange={(v) => void setBackground(v)} />
				</div>
				{#if plug.phone.proactiveBackground}<p class="hint">{android ? $_("phoneSchedule.bgCost") : $_("phoneSchedule.bgCostDesktop")}</p>{/if}
				{#if plug.phone.proactiveBackground && notifyDenied}<p class="hint warn">{$_("phoneSchedule.bgNoNotify")}</p>{/if}
				{#each pending as p (p.messageId)}
					<div class="row-toggle">
						<span>{$_("phoneSchedule.bgPending", { values: { time: clock(p.deliverAt), name: charName(p.characterId) } })}</span>
						<Button size="sm" variant="ghost" onclick={cancelPending}>{$_("common.cancel")}</Button>
					</div>
				{/each}
			{/if}
		</section>

		<!-- 폰 ↔ 대화 연결 (5-H-6, ADR-034 ⓓ): 이어진 상대 쪽 글을 얼마나 건넬지 -->
		<section>
			<h4>{$_("phoneExtra.linkHeading")}</h4>
			<div class="dt-grid">
				<label class="field">
					<span>{$_("phoneExtra.linkRecentLabel")}</span>
					<Input type="number" min="0" max="50" value={String(plug.phone.linkRecent ?? 10)} aria-label={$_("phoneExtra.linkRecentLabel")} onchange={(e) => save("phone", { linkRecent: clampInt(e.currentTarget.value, 0, 50, 10) })} />
				</label>
				<label class="field">
					<span>{$_("phoneExtra.linkBudgetLabel")}</span>
					<Input type="number" min="1" max="50" value={String(plug.phone.linkBudgetPercent ?? 10)} aria-label={$_("phoneExtra.linkBudgetLabel")} onchange={(e) => save("phone", { linkBudgetPercent: clampInt(e.currentTarget.value, 1, 50, 10) })} />
				</label>
			</div>
			<!-- SNS ↔ 메신저 (M48-12): 기본 꺼짐, 보내는 글이 늘어남 (AI 호출은 늘지 않음) -->
			<div class="row-toggle">
				<span>{$_("phoneExtra.snsLinkLabel")} <HelpTip text={$_("phoneExtra.snsLinkHint")} /></span>
				<Switch checked={!!plug.phone.snsLink} label={$_("phoneExtra.snsLinkLabel")} hideLabel onchange={(v) => save("phone", { snsLink: v })} />
			</div>
			<!-- AI가 채팅방에 초대: 기본 꺼짐 -->
			<div class="row-toggle">
				<span>{$_("phoneExtra.aiInviteLabel")} <HelpTip text={$_("phoneExtra.aiInviteHint")} /></span>
				<Switch checked={!!plug.phone.aiInvite} label={$_("phoneExtra.aiInviteLabel")} hideLabel onchange={(v) => save("phone", { aiInvite: v })} />
			</div>
		</section>

		{/if}
	{/if}

	{#if compact}
		<section>
			<h4>{$_("phoneExtra.advancedSettingsHeading")}</h4>
			<p class="hint">{$_("phoneExtra.advancedSettingsHint")}</p>
			<div>
				<Button size="sm" variant="secondary" onclick={() => nav.go({ page: "settings", tab: "phone" })}>{$_("phoneExtra.openAppSettingsBtn")}</Button>
			</div>
		</section>
	{:else}
		<!-- 폰 SNS (5-M-2, ADR-040 — 폰 기능의 앱): 새로고침 한 번의 게시물 수와 지시 -->
		<section>
			<h4>{$_("phoneExtra.snsSettingsHeading")}</h4>
			<label class="field">
				<span>{$_("phoneSns.feedCount")}</span>
				<Input type="number" min="5" max="15" value={String(plug?.sns?.feedCount ?? 10)} aria-label={$_("phoneSns.feedCount")} onchange={(e) => save("sns", { feedCount: clampInt(e.currentTarget.value, 5, 15, 10) })} />
			</label>
			{#if plugins.on("imagegen") && !!plug?.imageGen?.autoGenerate}
				<!-- 새로고침 때 모두 그리기 (5-M-2-4): 기본 꺼짐, 새로고침마다 게시물 수만큼 이미지 요금 -->
				<div class="row-toggle">
					<span>{$_("phoneSns.drawAll")}</span>
					<Switch checked={!!plug?.sns?.drawAll} label={$_("phoneSns.drawAll")} hideLabel onchange={(v) => save("sns", { drawAll: v })} />
				</div>
				<p class="hint">{$_("phoneSns.drawAllCost")}</p>
			{/if}
		</section>

		<section class="prompts">
			<h4>{$_("phoneExtra.promptsHeading")}</h4>
			{#if s}
				<div class="prompt-group">
					<h5>{$_("phoneExtra.modePromptHeading")}</h5>
					<p class="hint">{$_("phoneExtra.modePromptHint")}</p>
					<Textarea bind:value={phonePrompt} autosize maxRows={14} rows={5} mono aria-label={$_("phoneExtra.modePromptHeading")} />
					<div class="end">
						<Button size="sm" variant="ghost" disabled={phonePrompt === s.phoneModePrompt} onclick={() => (phonePrompt = s.phoneModePrompt)}>{$_("phoneExtra.revertBtn")}</Button>
						<Button size="sm" variant="primary" disabled={phonePrompt === s.phoneModePrompt} onclick={savePrompt}>{$_("common.save")}</Button>
					</div>
				</div>
			{/if}
			<div class="prompt-group">
				<h5>{$_("phoneExtra.profilePromptHeading")}</h5>
				<PromptSlotEditor key="phoneProfile" desc={$_("phoneExtra.profilePromptDesc")} vars={$_("phoneExtra.charNameVar")} />
			</div>
			<div class="prompt-group">
				<h5>{$_("phoneExtra.clockPromptHeading")}</h5>
				<PromptSlotEditor key="phoneClock" desc={$_("phoneExtra.clockPromptDesc")} vars={"{{now}} · {{char}} · {{user}}"} />
			</div>
			{#if plug}
				<div class="prompt-group">
					<h5>{$_("phoneExtra.linkPromptsHeading")}</h5>
					<PromptSlotEditor key="phoneLinkPhone" desc={$_("phoneExtra.linkPhonePromptDesc")} vars={"{{link_me}} · {{link_them}} · {{link_summary}} · {{link_messages}} · {{link_last}} · {{link_clock}} · {{phone_link}}"} />
					<PromptSlotEditor key="phoneLinkChat" desc={$_("phoneExtra.linkChatPromptDesc")} vars={"{{link_me}} · {{link_them}} · {{link_summary}} · {{link_messages}} · {{link_last}} · {{link_clock}} · {{phone_link}}"} />
					<PromptSlotEditor key="peekSummary" desc={$_("phoneExtra.peekSummaryPromptDesc")} vars={"<summary>"} />
					<PromptSlotEditor key="peekSummaryLine" desc={$_("phoneExtra.peekSummaryLineDesc")} vars={"{{peek_summary}}"} />
					<PromptSlotEditor key="snsLinkMessenger" desc={$_("phoneExtra.snsLinkMessengerDesc")} vars={"{{link_me}} · {{link_them}}"} />
					<PromptSlotEditor key="snsLinkFeed" desc={$_("phoneExtra.snsLinkFeedDesc")} vars={"{{owner}}"} />
					<PromptSlotEditor key="phoneMessageTimes" desc={$_("phoneExtra.messageTimesPromptDesc")} />
					<PromptSlotEditor key="phoneInvite" desc={$_("phoneExtra.invitePromptDesc")} vars={"{{char}} · {{names}} · <invite>"} />
				</div>
				<div class="prompt-group">
					<h5>{$_("phoneExtra.snsPromptHeading")}</h5>
					<PromptSlotEditor key="snsInstagram" desc={$_("phoneExtra.snsPromptDesc")} vars={"{{owner}} · {{count}}"} />
					<PromptSlotEditor key="snsReply" desc={$_("phoneExtra.snsReplyDesc")} vars={"{{author}} · {{owner}}"} />
					<PromptSlotEditor key="snsReact" desc={$_("phoneExtra.snsReactDesc")} vars={"{{owner}}"} />
				</div>
				<div class="prompt-group">
					<h5>{$_("phoneExtra.snsXPromptHeading")}</h5>
					<PromptSlotEditor key="snsX" desc={$_("phoneExtra.snsXPromptDesc")} vars={"{{owner}} · {{count}}"} />
					<PromptSlotEditor key="snsXReply" desc={$_("phoneExtra.snsXReplyDesc")} vars={"{{author}} · {{owner}}"} />
					<PromptSlotEditor key="snsXReact" desc={$_("phoneExtra.snsXReactDesc")} vars={"{{owner}}"} />
				</div>
				<div class="prompt-group">
					<h5>{$_("phoneExtra.snsThreadicPromptHeading")}</h5>
					<PromptSlotEditor key="snsThreadic" desc={$_("phoneExtra.snsThreadicPromptDesc")} vars={"{{owner}} · {{count}}"} />
					<PromptSlotEditor key="snsThreadicReply" desc={$_("phoneExtra.snsThreadicReplyDesc")} vars={"{{owner}} · {{title}}"} />
					<PromptSlotEditor key="snsThreadicReact" desc={$_("phoneExtra.snsThreadicReactDesc")} vars={"{{owner}}"} />
				</div>
			{/if}
		</section>
	{/if}
</div>

<style>
	.phone-settings {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	h4 {
		margin: 0;
		font-size: var(--text-sm);
	}
	h5 {
		margin: 0;
		font-size: var(--text-sm);
	}
	.prompt-group {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding-top: var(--space-2);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.field small,
	.hint {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.hint {
		margin: 0;
	}
	.hint.warn {
		color: var(--warning);
	}
	.end {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
	.row-toggle {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.dt-grid {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-2);
	}
</style>
