<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import type { LintSetting_Serialize as LintSetting } from "$/ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { Select, Switch, TagInput } from "$shared/ui";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	let cur = $state<LintSetting | null>(null);

	onMount(async () => {
		cur = await call(commands.getLintSetting(), { silent: true });
	});

	async function save(patch: Partial<LintSetting>) {
		cur = await call(commands.updateLintSetting(patch));
	}

	let bannedWords = $state<string[]>([]);
	$effect(() => {
		bannedWords = [...(cur?.bannedWords ?? [])];
	});
	$effect(() => {
		const next = [...new Set(bannedWords.map((w) => w.trim()).filter(Boolean))].slice(0, 100);
		if (cur && JSON.stringify(next) !== JSON.stringify(cur.bannedWords)) void save({ bannedWords: next });
	});
</script>

<Section title={$_("settings.lintSec.title")} lead={$_("settings.lintSec.lead")}>
	{#if cur}
		<Group>
			<Row label={$_("settings.lintSec.enable")} desc={$_("settings.lintSec.enableDesc")} nowrap>
				<Switch checked={cur.enabled} label={$_("settings.lintSec.enable")} hideLabel onchange={(v) => save({ enabled: v })} />
			</Row>
		</Group>
		{#if cur.enabled}
			<Group>
				<Row label={$_("settings.lintSec.unclosed")} desc={$_("settings.lintSec.unclosedDesc")} nowrap>
					<Switch checked={cur.unclosed === "fix"} label={$_("settings.lintSec.unclosed")} hideLabel onchange={(v) => save({ unclosed: v ? "fix" : "off" })} />
				</Row>
				<Row label={$_("settings.lintSec.repeat")} desc={$_("settings.lintSec.repeatDesc")} nowrap>
					<Switch checked={cur.repeat === "fix"} label={$_("settings.lintSec.repeat")} hideLabel onchange={(v) => save({ repeat: v ? "fix" : "off" })} />
				</Row>
				<Row label={$_("settings.lintSec.stuck")} desc={$_("settings.lintSec.stuckDesc")} nowrap>
					<Switch checked={cur.stuck === "fix"} label={$_("settings.lintSec.stuck")} hideLabel onchange={(v) => save({ stuck: v ? "fix" : "off" })} />
				</Row>
				<Row label={$_("settings.lintSec.impersonate")} desc={$_("settings.lintSec.impersonateDesc")} nowrap>
					<Switch checked={cur.impersonate === "fix"} label={$_("settings.lintSec.impersonate")} hideLabel onchange={(v) => save({ impersonate: v ? "fix" : "off" })} />
				</Row>
				<Row label={$_("settings.lintSec.banned")} desc={$_("settings.lintSec.bannedDesc")} nowrap>
					<Switch checked={cur.banned === "fix"} label={$_("settings.lintSec.banned")} hideLabel onchange={(v) => save({ banned: v ? "fix" : "off" })} />
				</Row>
				<Row label={$_("settings.lintSec.reasoning")} desc={$_("settings.lintSec.reasoningDesc")}>
					<Select
						value={cur.reasoning ?? "off"}
						aria-label={$_("settings.lintSec.reasoning")}
						options={[
							{ value: "off", label: $_("settings.lintSec.reasoningOff") },
							{ value: "remove", label: $_("settings.lintSec.reasoningRemove") },
							{ value: "fold", label: $_("settings.lintSec.reasoningFold") },
						]}
						onchange={(e) => save({ reasoning: e.currentTarget.value as LintSetting["reasoning"] })}
					/>
				</Row>
				{#if cur.banned === "fix"}
					<Row label={$_("settings.lintSec.bannedList")} desc={$_("settings.lintSec.bannedListDesc")} stacked>
						<TagInput bind:value={bannedWords} placeholder={$_("settings.lintSec.bannedPlaceholder")} label={$_("settings.lintSec.bannedList")} />
					</Row>
				{/if}
			</Group>

			<Group title={$_("settings.lintSec.formatGroup")}>
				<Row label={$_("settings.lintSec.straightQuotes")} desc={$_("settings.lintSec.straightQuotesDesc")} nowrap>
					<Switch checked={cur.straightQuotes} label={$_("settings.lintSec.straightQuotes")} hideLabel onchange={(v) => save({ straightQuotes: v })} />
				</Row>
				<Row label={$_("settings.lintSec.normalizeEllipsis")} desc={$_("settings.lintSec.normalizeEllipsisDesc")} nowrap>
					<Switch checked={cur.normalizeEllipsis} label={$_("settings.lintSec.normalizeEllipsis")} hideLabel onchange={(v) => save({ normalizeEllipsis: v })} />
				</Row>
				<Row label={$_("settings.lintSec.normalizeMarkdown")} desc={$_("settings.lintSec.normalizeMarkdownDesc")} nowrap>
					<Switch checked={cur.normalizeMarkdown} label={$_("settings.lintSec.normalizeMarkdown")} hideLabel onchange={(v) => save({ normalizeMarkdown: v })} />
				</Row>
				<Row label={$_("settings.lintSec.trimEmphasisSpaces")} desc={$_("settings.lintSec.trimEmphasisSpacesDesc")} nowrap>
					<Switch checked={cur.trimEmphasisSpaces} label={$_("settings.lintSec.trimEmphasisSpaces")} hideLabel onchange={(v) => save({ trimEmphasisSpaces: v })} />
				</Row>
				<Row label={$_("settings.lintSec.normalizeWhitespace")} desc={$_("settings.lintSec.normalizeWhitespaceDesc")} nowrap>
					<Switch checked={cur.normalizeWhitespace} label={$_("settings.lintSec.normalizeWhitespace")} hideLabel onchange={(v) => save({ normalizeWhitespace: v })} />
				</Row>
			</Group>
		{/if}
	{/if}
</Section>
