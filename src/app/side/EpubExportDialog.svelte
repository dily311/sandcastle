<script lang="ts">
	import type { EpubImageRefV1_Serialize as EpubImageRef } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import { formatEpubBytes } from "./collection.svelte";

	const app = useApp();
	const { collection } = app;
	const preview = $derived(collection.preview);

	function imageRefOf(index: number): EpubImageRef | undefined {
		return preview?.imageTable.find(img => img.index === index) ?? preview?.imageTable[index];
	}

	function chapterTitle(title: string, virtualOpening: boolean, index: number): string {
		if (title.trim()) return title;
		return virtualOpening ? t("chapters.opening") : t("chapters.number", { count: String(index + 1) });
	}

	function syncMetadataOnBlur() {
		if (!preview || collection.exporting) return;
		if (collection.metadataDirty) {
			void collection.refreshPreview({ keepAcks: true });
		}
	}
</script>

<Dialog title={t("epub.title")} wide onclose={collection.closeEpub}>
	<div class="epub-dialog">
		{#if collection.remoteBlocked}
			<div class="banner warn" role="alert">
				<p>{t("epub.remoteUnavailable")}</p>
			</div>
		{:else}
			{#if collection.androidRecovery}
				{@const recovery = collection.androidRecovery}
				<div class="banner warn" role="alert" data-epub-recovery>
					<div class="banner-head">
						<strong>{t("epub.recoveryTitle")}</strong>
						<Button disabled={collection.ackingRecovery} onclick={collection.ackAndroidRecovery}>
							{t("epub.recoveryAck")}
						</Button>
					</div>
					<p>{t("epub.recoveryBody", { code: recovery.outcomeCode })}</p>
					{#if recovery.autoDeleteBlocked}
						<p>{t("epub.recoveryBlocked", { uri: recovery.uri ?? recovery.displayName ?? "" })}</p>
					{:else if recovery.uri && !recovery.partialDeleted}
						<p>{t("epub.partialLeft", { uri: recovery.uri })}</p>
					{/if}
				</div>
			{/if}

			{#if collection.bookmarkNotice}
				<div class="banner info" role="status" data-epub-bookmark-notice>
					<p>
						{t("collection.bookmarkChapterNotice", {
							title: collection.bookmarkNotice.chapterTitle,
							count: String(collection.bookmarkNotice.entryCount),
						})}
					</p>
				</div>
			{/if}

			<div class="fields">
				<div onfocusout={syncMetadataOnBlur}>
					<TextField label={t("epub.bookTitle")} bind:value={collection.title} disabled={collection.exporting} />
				</div>
				<div onfocusout={syncMetadataOnBlur}>
					<TextField
						label={t("epub.author")}
						placeholder={t("epub.authorPlaceholder")}
						bind:value={collection.author}
						disabled={collection.exporting}
					/>
				</div>
			</div>

			{#if collection.loadingPreview && !preview}
				<p class="note" role="status">{t("epub.loading")}</p>
			{:else if preview}
				<section class="block">
					<div class="section-head">
						<h3>{t("epub.chapters")}</h3>
						<div class="inline-actions">
							<Button disabled={collection.exporting} onclick={collection.selectAllChapters}>
								{t("epub.selectAll")}
							</Button>
							<Button disabled={collection.exporting} onclick={collection.clearChapters}>
								{t("epub.selectNone")}
							</Button>
						</div>
					</div>
					<ul class="chapters">
						{#each preview.chapters as ch, i (ch.seq)}
							<li>
								<label class="chapter-row">
									<input
										type="checkbox"
										checked={ch.selected}
										disabled={collection.exporting}
										onchange={() => collection.toggleChapter(ch.seq)}
									/>
									<span class="chapter-name">{chapterTitle(ch.title, ch.virtualOpening, i)}</span>
									<span class="chapter-meta">
										{t("epub.chapterMeta", { prose: String(ch.proseCount), images: String(ch.imageCount) })}
									</span>
									{#if ch.empty}
										<span class="pill">{t("epub.emptyChapter")}</span>
									{/if}
								</label>
							</li>
						{/each}
					</ul>
					<p class="summary">
						{t("epub.summary", {
							selected: String(preview.selectedChapterCount),
							output: String(preview.outputChapterCount),
							entries: String(preview.totalEntries),
							size: formatEpubBytes(preview.estimatedBytes),
						})}
					</p>
					{#if preview.blockReason === "EMPTY_BOOK" || (!preview.canExport && preview.coverStatus !== "broken")}
						<p class="banner warn" role="alert">{t("epub.emptyBook")}</p>
					{/if}
				</section>

				<section class="block">
					<div class="toggle-row">
						<div class="toggle-copy">
							<span class="label-title">{t("epub.includeIllustrations")}</span>
							<p class="note">{t("epub.includeIllustrationsHelp")}</p>
						</div>
						<Switch
							label={t("epub.includeIllustrations")}
							checked={collection.includeIllustrations}
							disabled={collection.exporting}
							onchange={collection.setIncludeIllustrations}
						/>
					</div>
				</section>

				<section class="block">
					<div class="section-head">
						<h3>{t("epub.cover")}</h3>
					</div>
					<div class="covers">
						<button
							type="button"
							class="cover-card sc-press"
							class:picked={collection.coverSha256 === null}
							aria-pressed={collection.coverSha256 === null}
							disabled={collection.exporting}
							onclick={() => collection.setCover(null)}
						>
							<span class="cover-empty">{t("epub.noCover")}</span>
						</button>
						{#each collection.covers as cand (cand.sha256)}
							<button
								type="button"
								class="cover-card sc-press"
								class:picked={collection.coverSha256 === cand.sha256}
								aria-pressed={collection.coverSha256 === cand.sha256}
								disabled={collection.exporting}
								onclick={() => collection.setCover(cand.sha256)}
							>
								<span class="cover-thumb">
									<Picture sha256={cand.sha256} storyId={collection.epubStoryId} thumbnail lazy />
								</span>
								<span class="cover-meta">
									<span class="pill">{t(`epub.coverStatus.${cand.status}`)}</span>
									{#if cand.isStoryCover}
										<span class="pill">{t("epub.storyCover")}</span>
									{/if}
								</span>
							</button>
						{/each}
					</div>
					{#if collection.coversNext !== null}
						<Button disabled={collection.loadingCovers || collection.exporting} onclick={() => collection.loadCovers(false)}>
							{t("epub.moreCovers")}
						</Button>
					{/if}
					{#if preview.coverStatus === "broken"}
						<p class="banner danger" role="alert">{t("epub.brokenCoverNotice")}</p>
					{/if}
				</section>

				{#if preview.warnings.length > 0 || preview.sanitizeBudgetDroppedCount > 0}
					<section class="block">
						<h3>{t("epub.warnings")}</h3>
						<ul class="notes-list">
							{#if preview.sanitizeBudgetDroppedCount > 0}
								<li>{t("epub.warning.sanitizeBudget", { count: String(preview.sanitizeBudgetDroppedCount) })}</li>
							{/if}
							{#each preview.warnings as warn, idx (`${warn.code}-${idx}`)}
								{#if warn.code === "emptyChapterOmitted"}
									<li>{t("epub.warning.emptyChapter", { title: warn.title || t("chapters.opening") })}</li>
								{:else if warn.code === "largeBookWarning"}
									<li>{t("epub.warning.largeBook", { size: formatEpubBytes(warn.estimatedBytes) })}</li>
								{/if}
							{/each}
						</ul>
					</section>
				{/if}

				{#if preview.brokenImages.length > 0}
					<section class="block banner danger" data-epub-broken>
						<div class="section-head">
							<h3>{t("epub.brokenImages", { count: String(preview.brokenImages.length) })}</h3>
							<Button disabled={collection.loadingPreview || collection.exporting} onclick={collection.reverifyBroken}>
								{t("epub.reverify")}
							</Button>
						</div>
						<ul class="notes-list">
							{#each preview.brokenImages as img (`${img.sha256}-${img.sourceSeq}`)}
								<li>{img.sha256.slice(0, 12)} · {t(`epub.issue.${img.reason}`)} · #{img.sourceSeq}</li>
							{/each}
						</ul>
						<label class="ack-row">
							<input
								type="checkbox"
								checked={collection.allBrokenAcknowledged}
								disabled={collection.exporting}
								onchange={e => collection.setAckBroken(e.currentTarget.checked)}
							/>
							<span>{t("epub.ackBroken")}</span>
						</label>
					</section>
				{/if}

				{#if preview.convertedImages.length > 0}
					<section class="block banner warn" data-epub-converted>
						<h3>{t("epub.convertedImages", { count: String(preview.convertedImages.length) })}</h3>
						<ul class="notes-list">
							{#each preview.convertedImages as img (img.sha256)}
								<li>{img.sha256.slice(0, 12)} · {img.fromMime} → {img.toMime} ({img.width}×{img.height})</li>
							{/each}
						</ul>
						<label class="ack-row">
							<input
								type="checkbox"
								checked={collection.allConvertedAcknowledged}
								disabled={collection.exporting}
								onchange={e => collection.setAckConverted(e.currentTarget.checked)}
							/>
							<span>{t("epub.ackConverted")}</span>
						</label>
					</section>
				{/if}

				{#if collection.entries.length > 0}
					<section class="block">
						<h3>{t("epub.readingPreview")}</h3>
						<div class="reader-preview">
							{#each collection.entries as entry (entry.seq)}
								<article class="preview-entry">
									{#each entry.blocks as block, bIdx (`${entry.seq}-${bIdx}`)}
										{#if block.kind === "dialogue"}
											<p class="speaker">{block.speaker}</p>
										{/if}
										{#each block.paragraphs as para, pIdx (`${entry.seq}-${bIdx}-${pIdx}`)}
											<p class="prose">{para}</p>
										{/each}
									{/each}
									{#if entry.imageRefs.length > 0}
										<div class="inline-images">
											{#each entry.imageRefs as refIdx, rIdx (`${entry.seq}-img-${rIdx}`)}
												{@const ref = imageRefOf(refIdx)}
												{#if ref}
													<span class="inline-thumb">
														<Picture sha256={ref.sha256} storyId={collection.epubStoryId} thumbnail lazy />
													</span>
												{/if}
											{/each}
										</div>
									{/if}
									{#if entry.truncated || entry.omittedBlockCount > 0 || entry.omittedPlacementCount > 0}
										<p class="note">{t("epub.truncatedEntry")}</p>
									{/if}
								</article>
							{/each}
						</div>
						{#if collection.entriesNext !== null}
							<Button disabled={collection.loadingEntries || collection.exporting} onclick={() => collection.loadEntries(false)}>
								{t("epub.moreEntries")}
							</Button>
						{/if}
					</section>
				{/if}
			{/if}

			<div class="banner info" role="note" data-epub-privacy-notice>
				<p>{t("epub.privacyNotice")}</p>
			</div>

			{#if collection.outcomeNotice}
				<div
					class="banner"
					class:info={collection.outcomeNotice.kind === "info"}
					class:warn={collection.outcomeNotice.kind === "warn"}
					class:danger={collection.outcomeNotice.kind === "error"}
					role={collection.outcomeNotice.kind === "info" ? "status" : "alert"}
					data-epub-outcome
				>
					<p>{collection.outcomeNotice.text}</p>
				</div>
			{/if}

			{#if collection.exporting}
				<div class="progress-wrap" role="status">
					<progress
						value={collection.progress?.done ?? 0}
						max={Math.max(1, collection.progress?.total ?? 1)}
					></progress>
					<span class="note">
						{#if collection.progress}
							{t("epub.progress", {
								phase: collection.progress.phase,
								done: String(collection.progress.done),
								total: String(collection.progress.total),
							})}
						{:else}
							{t("epub.saving")}
						{/if}
					</span>
				</div>
			{/if}
		{/if}

		<div class="footer">
			{#if collection.exporting}
				<Button look="danger" disabled={collection.cancelling} onclick={collection.cancelExport}>
					{t(collection.cancelling ? "epub.cancelling" : "epub.cancel")}
				</Button>
			{:else}
				<Button onclick={collection.closeEpub}>{t("common.close")}</Button>
				{#if !collection.remoteBlocked}
					<Button look="primary" disabled={!collection.canSave} onclick={collection.exportBook}>
						{t("epub.save")}
					</Button>
				{/if}
			{/if}
		</div>
	</div>
</Dialog>

<style>
	.epub-dialog {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		max-height: var(--height-space);
		overflow-y: auto;
	}
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(var(--width-tile), 1fr));
		gap: var(--space-12);
	}
	.block {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.section-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.inline-actions {
		display: flex;
		align-items: center;
		gap: var(--space-6);
	}
	h3,
	.label-title {
		font: var(--text-body-strong);
	}
	.chapters,
	.notes-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.chapter-row {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-row);
		padding: var(--space-4) var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		cursor: pointer;
	}
	.chapter-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.chapter-meta,
	.summary,
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.pill {
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-selected);
		color: var(--color-on-selected);
		font: var(--text-caption);
	}
	.toggle-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
	.toggle-copy {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-2);
	}
	.covers {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--width-tile-small), 1fr));
		gap: var(--space-8);
	}
	.cover-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-6);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		text-align: center;
	}
	.cover-card.picked {
		border-color: var(--color-accent);
		background-color: var(--color-accent-soft);
	}
	.cover-thumb,
	.cover-empty {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 100%;
		overflow: hidden;
		border-radius: var(--radius-small);
		aspect-ratio: 3 / 4;
		font: var(--text-caption);
	}
	.cover-thumb :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.cover-meta {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-4);
	}
	.reader-preview {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
		max-height: var(--height-composer-max);
		padding: var(--space-10);
		overflow-y: auto;
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	.preview-entry {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.speaker {
		font: var(--text-caption-strong);
	}
	.prose {
		font: var(--text-body);
	}
	.inline-images {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-6);
	}
	.inline-thumb {
		width: var(--width-cell);
		overflow: hidden;
		border-radius: var(--radius-small);
		aspect-ratio: 4 / 3;
	}
	.inline-thumb :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.banner {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		font: var(--text-caption);
	}
	.banner.info {
		background-color: var(--color-accent-soft);
		color: var(--color-text);
	}
	.banner.warn {
		background-color: var(--color-yellow-soft);
		color: var(--color-yellow-text);
	}
	.banner.danger {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.banner-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.ack-row {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		cursor: pointer;
		font: var(--text-caption-medium);
	}
	.progress-wrap {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	progress {
		width: 100%;
		height: var(--height-meter);
	}
	.footer {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
