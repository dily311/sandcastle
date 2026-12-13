<script lang="ts">
	import { Copy, EllipsisVertical, FileText, Info, Pencil, Trash2, X } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { describeSrc, imageViewer } from "$shared/stores/imageViewer.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import ContextMenu, { type MenuItem } from "./ContextMenu.svelte";
	import Dialog from "./Dialog.svelte";
	import IconButton from "./IconButton.svelte";

	const img = $derived(imageViewer.current);
	const info = $derived(img ? describeSrc(img.src) : null);
	const title = $derived(img?.name || info?.name || "");

	let dialog: HTMLDialogElement | undefined = $state();
	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	let imgEl: HTMLImageElement | undefined = $state();
	let details = $state<{ label: string; value: string }[] | null>(null);

	$effect(() => {
		if (!dialog) return;
		if (img && !dialog.open) dialog.showModal?.();
		if (!img && dialog.open) dialog.close?.();
		if (!img) {
			menu = null;
			details = null;
		}
	});
	$effect(() => {
		void img?.src;
		details = null;
	});
	function openMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}
	const KB = 1024;
	const sizeText = (n: number) => (n >= KB * KB ? `${(n / KB / KB).toFixed(1)}MB` : `${Math.max(1, Math.round(n / KB))}KB`);
	async function showInfo() {
		if (!img) return;
		const rows: { label: string; value: string }[] = [];
		if (title) rows.push({ label: $_("sharedControls.viewerName"), value: title });
		if (info?.path) rows.push({ label: $_("sharedControls.viewerPath"), value: info.path });
		if (imgEl?.naturalWidth) rows.push({ label: $_("sharedControls.viewerSize"), value: `${imgEl.naturalWidth} × ${imgEl.naturalHeight}px` });
		const ext = /\.([a-z0-9]+)$/i.exec(title)?.[1];
		if (ext) rows.push({ label: $_("sharedControls.viewerFormat"), value: ext.toUpperCase() });
		details = [...rows, ...(img.info ?? [])];
		try {
			const blob = await (await fetch(img.src)).blob();
			if (details && imageViewer.current === img) details = [...details, { label: $_("sharedControls.viewerFileSize"), value: sizeText(blob.size) }];
		} catch {
			// ignore fetch error
		}
	}

	function oncontextmenu(e: MouseEvent) {
		e.preventDefault();
		menu = { x: e.clientX, y: e.clientY };
	}

	async function copyImage() {
		if (!img) return;
		try {
			const blob = await (await fetch(img.src)).blob();
			const png = blob.type === "image/png" ? blob : await toPng(blob);
			await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
			toasts.show({ tone: "success", message: $_("sharedControls.viewerCopiedImg"), log: false });
		} catch (e) {
			toasts.error($_("sharedControls.viewerCopyImgErr"), String(e));
		}
	}
	async function toPng(blob: Blob): Promise<Blob> {
		const bmp = await createImageBitmap(blob);
		const canvas = document.createElement("canvas");
		canvas.width = bmp.width;
		canvas.height = bmp.height;
		canvas.getContext("2d")?.drawImage(bmp, 0, 0);
		return new Promise((resolve, reject) => canvas.toBlob((b) => (b ? resolve(b) : reject(new Error($_("sharedControls.viewerConvertErr")))), "image/png"));
	}
	async function copyName() {
		try {
			await navigator.clipboard.writeText(title);
			toasts.show({ tone: "success", message: $_("sharedControls.viewerCopiedName"), log: false });
		} catch (e) {
			toasts.error($_("sharedControls.viewerCopyErr"), String(e));
		}
	}

	const extra = $derived<MenuItem[]>(typeof img?.extraItems === "function" ? img.extraItems() : (img?.extraItems ?? []));
	const items = $derived<MenuItem[]>([
		{ label: $_("viewer.copyImage"), icon: Copy, onselect: copyImage },
		{ label: $_("viewer.copyName"), icon: FileText, disabled: !title, onselect: copyName },
		{ label: $_("viewer.showInfo"), icon: Info, onselect: showInfo },
		...(extra.length ? [{ ...extra[0], separator: true }, ...extra.slice(1)] : []),
		...(img?.rename ? [{ label: $_("common.rename"), icon: Pencil, separator: true, onselect: () => void img.rename?.() }] : []),
		...(img?.remove ? [{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void img.remove?.() }] : []),
	]);
</script>

<dialog bind:this={dialog} class="image-viewer" aria-label={$_("sharedControls.viewerAria")} onclose={() => imageViewer.close()} onclick={(e) => e.target === dialog && imageViewer.close()}>
	{#if img}
		<figure>
			<div class="top">
				<div class="cap" role="group" aria-label={$_("sharedControls.viewerFilenameAria")}>
					<span class="name">{title || $_("sharedControls.viewerImgFallback")}</span>
				</div>
				<div class="actionBtn">
					<IconButton label={$_("sharedControls.viewerMenuAria")} size="sm" variant="static-white" onclick={openMenu}><EllipsisVertical /></IconButton>
					<IconButton label={$_("common.close")} size="sm" variant="static-white" onclick={() => imageViewer.close()}><X /></IconButton>
				</div>
			</div>
			<img bind:this={imgEl} src={img.src} alt={title} {oncontextmenu} />
		</figure>
	{/if}
	<ContextMenu at={menu} {items} label={$_("sharedControls.viewerMenuAria")} onclose={() => (menu = null)} />
</dialog>

<Dialog open={!!details} title={$_("sharedControls.viewerInfoTitle")} size="md" onclose={() => (details = null)}>
	<dl class="details">
		{#each details ?? [] as d, i (`${d.label}-${i}`)}
			<dt>{d.label}</dt>
			<dd>
				<span>{d.value}</span>
				{#if d.value.length > 24}
					<button
						type="button"
						class="copy-val"
						aria-label={$_("sharedControls.viewerCopyFieldAria", { values: { label: d.label } })}
						title={$_("sharedControls.viewerCopyFieldAria", { values: { label: d.label } })}
						onclick={() => navigator.clipboard.writeText(d.value).then(() => toasts.show({ tone: "success", message: $_("sharedControls.viewerCopiedField", { values: { label: d.label } }), log: false }), () => toasts.error($_("sharedControls.viewerCopyFailed")))}
					><Copy /></button>
				{/if}
			</dd>
		{/each}
	</dl>
</Dialog>

<style>
	.image-viewer {
		width: 100vw;
		max-width: 100vw;
		height: 100vh;
		height: 100dvh;
		max-height: none;
		margin: 0;
		padding: var(--space-4);
		border: none;
		background: transparent;
		color: var(--text);
		overflow: hidden;
	}
	.image-viewer[open] {
		display: grid;
		place-items: center;
	}
	.image-viewer::backdrop {
		background: rgb(0 0 0 / 0.72);
	}
	figure {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-2);
		max-width: 100%;
		max-height: 100%;
		margin: 0;
	}
	.top {
		width: 100%;
		display: flex;
		justify-content: space-between;
	}
	.cap {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		max-width: min(100%, 640px);
		font-size: var(--text-sm);
		color: var(--static-white);
	}
	.name {
		min-width: 0;
		overflow-wrap: anywhere;
	}
	img {
		display: block;
		min-height: 0;
		max-width: 100%;
		max-height: calc(100dvh - var(--space-4) * 2 - 80px - var(--safe-top, 0px) - var(--safe-bottom, 0px));
		object-fit: contain;
		border-radius: var(--radius-md);
		-webkit-touch-callout: none;
	}
	.details {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: 8px var(--space-3);
		margin: 0;
		font-size: var(--text-sm);
	}
	.details dt {
		color: var(--text-faint);
		white-space: nowrap;
	}
	.details dd {
		margin: 0;
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		color: var(--text);
		overflow-wrap: anywhere;
		white-space: pre-wrap;
		user-select: text;
	}
	.details dd span {
		flex: 1;
		min-width: 0;
	}
	.copy-val {
		flex: none;
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		padding: 0;
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}
	.copy-val:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.copy-val :global(svg) {
		width: 14px;
		height: 14px;
	}
</style>
