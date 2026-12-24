import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { choosePictures } from "$/app/choosing.svelte";
import { pick, stage } from "$/app/files";
import { freeName } from "$/app/names";
import { assetsOf } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import { showError, showInfo } from "$/ui/notices.svelte";

/** Pictures of one person by name. Story cards show them by it. */
export function createCharacterPictures(app: AppState, person: () => Person) {
	let busy = $state(false);
	const list = $derived(assetsOf(person()).expressions);
	const save = (next: typeof list) => app.setExpressions(person().id, next);

	async function bring(files: File[]) {
		busy = true;
		try {
			const next = [...list];
			for (const file of files.filter(f => !/\.zip$/i.test(f.name))) {
				const sha = await app.savePicture(file);
				const label = file.name.replace(/\.[^.]+$/, "").trim();
				if (!sha || !label) continue;
				const at = next.findIndex(e => e.label === label);
				if (at < 0) next.push({ label, blobSha256: sha });
				else next[at] = { label, blobSha256: sha };
			}
			if (next.length !== list.length || next.some((e, i) => e !== list[i])) await save(next);
			for (const file of files.filter(f => /\.zip$/i.test(f.name))) {
				const { skipped } = await app.commands.assetsImportZipV1({ targetKind: "person", targetId: person().id, sourcePath: await stage(app.commands, file), replaceAll: false });
				if (skipped.length) showInfo(t("sticker.skipped", { count: String(skipped.length) }));
				await app.load();
			}
		} catch (error) {
			showError(t("error.picture"), error);
		}
		busy = false;
	}
	return {
		get busy() {
			return busy;
		},
		get list() {
			return list;
		},
		async add() {
			const [picture] = await choosePictures({ files: { accept: "image/*", take: files => void bring(files) } });
			if (picture) await save([...list, { label: freeName(picture.name, list.map(e => e.label)), blobSha256: picture.sha256 }]);
		},
		async unpack() {
			const files = await pick(".zip", true);
			if (files.length) await bring(files);
		},
		/** False when the name is empty or taken. */
		rename(at: number, name: string): boolean {
			const label = name.trim();
			if (!label || list.some((e, i) => i !== at && e.label === label)) return false;
			if (label !== list[at].label) void save(list.map((e, i) => (i === at ? { ...e, label } : e)));
			return true;
		},
		remove: (at: number) => void save(list.filter((_, i) => i !== at)),
	};
}
