<script lang="ts">
	// 메시지 linter 규칙 (3-B, ADR-014) + 자동 재생성 (Q2-A 통합, 기기 전용 유료 옵션)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Input, Select, Switch, TagInput } from "$shared/ui";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import { current, ensureLoaded, save } from "./pluginSettingForm.svelte";

	onMount(ensureLoaded);
	const cur = $derived(current());

	const clampAttempts = (v: string) => Math.max(1, Math.min(3, Math.floor(Number(v)) || 1));

	// linter 금지어 목록
	let bannedWords = $state<string[]>([]);
	$effect(() => {
		bannedWords = [...(cur?.lint.bannedWords ?? [])];
	});
	$effect(() => {
		const next = [...new Set(bannedWords.map((w) => w.trim()).filter(Boolean))].slice(0, 100);
		if (cur && JSON.stringify(next) !== JSON.stringify(cur.lint.bannedWords)) void save("lint", { bannedWords: next });
	});

	// 자동 재생성 금지어 목록 (기기 전용)
	let rewriteBannedWords = $state<string[]>([]);
	$effect(() => {
		rewriteBannedWords = [...(cur?.rewrite.bannedWords ?? [])];
	});
	$effect(() => {
		const next = [...new Set(rewriteBannedWords.map((w) => w.trim()).filter(Boolean))].slice(0, 100);
		if (cur && JSON.stringify(next) !== JSON.stringify(cur.rewrite.bannedWords)) void save("rewrite", { bannedWords: next });
	});
</script>

<Section title={$_("settings.lintSec.title")} lead={$_("settings.lintSec.lead")}>
	{#if cur}
		<Group>
			<Row label={$_("settings.lintSec.unclosed")} desc={$_("settings.lintSec.unclosedDesc")} nowrap>
				<Switch checked={cur.lint.unclosed === "fix"} label={$_("settings.lintSec.unclosed")} hideLabel onchange={(v) => save("lint", { unclosed: v ? "fix" : "off" })} />
			</Row>
			<Row label={$_("settings.lintSec.repeat")} desc={$_("settings.lintSec.repeatDesc")} nowrap>
				<Switch checked={cur.lint.repeat === "fix"} label={$_("settings.lintSec.repeat")} hideLabel onchange={(v) => save("lint", { repeat: v ? "fix" : "off" })} />
			</Row>
			<Row label={$_("settings.lintSec.stuck")} desc={$_("settings.lintSec.stuckDesc")} nowrap>
				<Switch checked={cur.lint.stuck === "fix"} label={$_("settings.lintSec.stuck")} hideLabel onchange={(v) => save("lint", { stuck: v ? "fix" : "off" })} />
			</Row>
			<Row label={$_("settings.lintSec.impersonate")} desc={$_("settings.lintSec.impersonateDesc")} nowrap>
				<Switch checked={cur.lint.impersonate === "fix"} label={$_("settings.lintSec.impersonate")} hideLabel onchange={(v) => save("lint", { impersonate: v ? "fix" : "off" })} />
			</Row>
			<Row label={$_("settings.lintSec.banned")} desc={$_("settings.lintSec.bannedDesc")} nowrap>
				<Switch checked={cur.lint.banned === "fix"} label={$_("settings.lintSec.banned")} hideLabel onchange={(v) => save("lint", { banned: v ? "fix" : "off" })} />
			</Row>
			<Row label={$_("settings.lintSec.reasoning")} desc={$_("settings.lintSec.reasoningDesc")}>
				<Select
					value={cur.lint.reasoning ?? "off"}
					aria-label={$_("settings.lintSec.reasoning")}
					options={[
						{ value: "off", label: $_("settings.lintSec.reasoningOff") },
						{ value: "remove", label: $_("settings.lintSec.reasoningRemove") },
						{ value: "fold", label: $_("settings.lintSec.reasoningFold") },
					]}
					onchange={(e) => save("lint", { reasoning: e.currentTarget.value as "off" | "remove" | "fold" })}
				/>
			</Row>
			{#if cur.lint.banned === "fix"}
				<Row label={$_("settings.lintSec.bannedList")} desc={$_("settings.lintSec.bannedListDesc")} stacked>
					<TagInput bind:value={bannedWords} placeholder={$_("settings.lintSec.bannedPlaceholder")} label={$_("settings.lintSec.bannedList")} />
				</Row>
			{/if}
		</Group>

		<Group title={$_("settings.lintSec.formatGroup")}>
			<Row label={$_("settings.lintSec.straightQuotes")} desc={$_("settings.lintSec.straightQuotesDesc")} nowrap>
				<Switch checked={!!cur.lint.straightQuotes} label={$_("settings.lintSec.straightQuotes")} hideLabel onchange={(v) => save("lint", { straightQuotes: v })} />
			</Row>
			<Row label={$_("settings.lintSec.normalizeEllipsis")} desc={$_("settings.lintSec.normalizeEllipsisDesc")} nowrap>
				<Switch checked={!!cur.lint.normalizeEllipsis} label={$_("settings.lintSec.normalizeEllipsis")} hideLabel onchange={(v) => save("lint", { normalizeEllipsis: v })} />
			</Row>
			<Row label={$_("settings.lintSec.normalizeMarkdown")} desc={$_("settings.lintSec.normalizeMarkdownDesc")} nowrap>
				<Switch checked={!!cur.lint.normalizeMarkdown} label={$_("settings.lintSec.normalizeMarkdown")} hideLabel onchange={(v) => save("lint", { normalizeMarkdown: v })} />
			</Row>
			<Row label={$_("settings.lintSec.trimEmphasisSpaces")} desc={$_("settings.lintSec.trimEmphasisSpacesDesc")} nowrap>
				<Switch checked={!!cur.lint.trimEmphasisSpaces} label={$_("settings.lintSec.trimEmphasisSpaces")} hideLabel onchange={(v) => save("lint", { trimEmphasisSpaces: v })} />
			</Row>
			<Row label={$_("settings.lintSec.normalizeWhitespace")} desc={$_("settings.lintSec.normalizeWhitespaceDesc")} nowrap>
				<Switch checked={!!cur.lint.normalizeWhitespace} label={$_("settings.lintSec.normalizeWhitespace")} hideLabel onchange={(v) => save("lint", { normalizeWhitespace: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.rewriteSec.title")}>
			<Row label={$_("settings.rewriteSec.enable")} desc={$_("settings.rewriteSec.enableDesc")} nowrap>
				<Switch checked={!!cur.rewrite.enabled} label={$_("settings.rewriteSec.enable")} hideLabel onchange={(v) => save("rewrite", { enabled: v })} />
			</Row>
			{#if cur.rewrite.enabled}
				<Row label={$_("settings.rewriteSec.maxAttempts")}>
					<Input type="number" min="1" max="3" value={String(cur.rewrite.maxAttempts)} onchange={(e) => save("rewrite", { maxAttempts: clampAttempts(e.currentTarget.value) })} />
				</Row>
				<Row label={$_("settings.rewriteSec.banned")} desc={$_("settings.rewriteSec.bannedDesc")}>
					<Switch checked={cur.rewrite.banned} label={$_("settings.rewriteSec.banned")} hideLabel onchange={(v) => save("rewrite", { banned: v })} />
				</Row>
				{#if cur.rewrite.banned}
					<Row label={$_("settings.rewriteSec.bannedList")} desc={$_("settings.rewriteSec.bannedListDesc")} stacked>
						<TagInput bind:value={rewriteBannedWords} placeholder={$_("settings.rewriteSec.bannedPlaceholder")} label={$_("settings.rewriteSec.bannedList")} />
					</Row>
				{/if}
				<Row label={$_("settings.rewriteSec.stuck")}>
					<Switch checked={cur.rewrite.stuck} label={$_("settings.rewriteSec.stuck")} hideLabel onchange={(v) => save("rewrite", { stuck: v })} />
				</Row>
			{/if}
		</Group>
	{/if}
</Section>
