<script lang="ts">
	import { _ } from "svelte-i18n";
	import { absolute, relative } from "./time";
	import RichText from "./RichText.svelte";
	import type { SceneEvent } from "./types";

	let { event }: { event: SceneEvent } = $props();

	const isAi = $derived(event.kind === "assistant");
	const isUser = $derived(event.kind === "user");
	const speakerLabel = $derived(
		event.actor?.name || (isUser ? $_("scene.meFallback") : isAi ? "AI" : $_("scene.systemFallback")),
	);
	const initial = $derived((speakerLabel.trim()[0] ?? "?").toUpperCase());
</script>

<div
	class="block sc-msg"
	class:ai={isAi}
	class:user={isUser}
	class:sc-msg-ai={isAi}
	class:sc-msg-user={isUser}
	id="msg-{event.story}-{event.seq}"
	data-no={event.seq}
>
	<div class="msg-main">
		<div class="who sc-msg-head">
			<span class="avatar sc-avatar" class:avatar-user={isUser} aria-hidden="true">
				<span class="initial">{initial}</span>
			</span>
			<div class="who-meta">
				<span class="no sc-msg-no">#{event.seq}</span><b class="sc-msg-name">{speakerLabel}</b>
				<span class="stamp">
					<time datetime={new Date(event.at).toISOString()} title={absolute(event.at)}>{relative(event.at)}</time>
				</span>
			</div>
		</div>
		<div class="msg-contents">
			<div class="msg-body sc-msg-body">
				<RichText text={event.body} />
			</div>
		</div>
	</div>
</div>

<style>
	.block {
		position: relative;
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		scroll-margin-top: var(--space-6);
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover {
			background: var(--surface-2);
		}
	}
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.msg-body {
		display: contents;
	}
	.who {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.avatar {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: var(--accent-soft);
		color: var(--accent-text);
		font-size: var(--text-xs);
		font-weight: 700;
		overflow: hidden;
	}
	.avatar.avatar-user {
		background: var(--accent);
		color: var(--text-on-accent);
	}
	.who-meta {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-width: 0;
	}
	.who b {
		white-space: nowrap;
	}
	.no {
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.stamp {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px 6px;
		color: var(--text-faint);
	}
	.stamp time {
		cursor: help;
	}
</style>
