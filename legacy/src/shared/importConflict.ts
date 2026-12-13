// 파일 가져오기 이름 충돌 확인·해결 (캐릭터·로어북·프리셋·정규식·빠른 답장·대화·게임·캐릭터 팩 공용)
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import type { ImportConflictMode, SillyTavernKind } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { chooseAction } from "$shared/stores/confirm.svelte";

export type ImportConflictKind = SillyTavernKind | "game" | "pack";
export type ImportConflictChoice = "overwrite" | "keep" | "skip";

/** 여러 파일을 한 번에 가져올 때 "남은 충돌에도 같은 선택 적용" 상태를 공유 */
export class ImportConflictBatch {
	remembered: ImportConflictChoice | null = null;
	constructor(public total = 1) {}
	get isBatch() {
		return this.total > 1;
	}
}

const tr = (key: string, values?: Record<string, string | number>) => get(_)(key, values ? { values } : undefined);

/**
 * 같은 이름의 항목이 이미 있을 때 사용자에게 덮어쓰기/새로 추가/건너뛰기(취소)를 묻는다.
 * 충돌이 없으면(names가 비어 있으면) 바로 `"keep"`을 돌려준다.
 */
export async function resolveImportConflict(opts: {
	kind: ImportConflictKind;
	names: string[];
	batch?: ImportConflictBatch;
	/** 남은 파일 수 (1개 이상일 때만 "남은 충돌에도 같은 선택 적용" 체크박스를 띄움) */
	remaining?: number;
}): Promise<ImportConflictChoice> {
	const { kind, names, batch } = opts;
	if (!names.length) return "keep";
	if (batch?.remembered) return batch.remembered;

	const kindLabel = tr(`importConflict.kind.${kind}`);
	const message =
		names.length === 1
			? tr("importConflict.messageSingle", { name: names[0], kind: kindLabel })
			: tr("importConflict.messageMany", { first: names[0], rest: names.length - 1, kind: kindLabel });
	const isBatch = batch?.isBatch ?? false;
	const showApplyAll = (opts.remaining ?? (isBatch ? 1 : 0)) > 0;
	const actions = [
		...(isBatch ? [{ id: "skip", label: tr("importConflict.skip"), variant: "ghost" as const }] : []),
		{ id: "keep", label: tr("importConflict.keepBoth"), variant: "secondary" as const },
		{ id: "overwrite", label: tr("importConflict.overwrite"), variant: "danger" as const },
	];
	const res = await chooseAction({
		title: tr("importConflict.title", { kind: kindLabel }),
		message,
		hideCancel: isBatch,
		checkbox: showApplyAll ? { label: tr("importConflict.applyToAll"), checked: false } : undefined,
		actions,
	});

	const choice: ImportConflictChoice = res?.action === "overwrite" ? "overwrite" : res?.action === "keep" ? "keep" : "skip";
	if (res?.checked && batch) {
		batch.remembered = choice;
	}
	return choice;
}

/** ImportConflictChoice -> Rust ImportConflictMode (skip이면 null) */
export function toConflictMode(choice: ImportConflictChoice): ImportConflictMode | null {
	if (choice === "skip") return null;
	return choice === "overwrite" ? "overwrite" : "keepBoth";
}

/**
 * SillyTavern 파일의 충돌을 검사하고 필요하면 사용자에게 묻는다.
 * - `"overwrite"` | `"keepBoth"`: 해당 모드로 가져오기를 진행
 * - `null`: 사용자가 취소/건너뛰기를 선택함
 * - 검사 자체가 실패(지원하지 않는 파일 등)하면 `"keepBoth"`를 돌려주어 원래 가져오기 오류 흐름을 타게 한다.
 */
export async function resolveSillyTavernConflict(
	path: string,
	opts: {
		name?: string | null;
		characterId?: string | null;
		presetId?: string | null;
		batch?: ImportConflictBatch;
		remaining?: number;
		source?: string;
	} = {},
): Promise<ImportConflictMode | null> {
	const info = await call(commands.checkSillytavernConflicts(path, opts.name ?? null, opts.characterId ?? null, opts.presetId ?? null), {
		source: opts.source ?? "import",
		silent: true,
	}).catch(() => null);
	if (!info || !info.conflictingNames.length) return "keepBoth";
	const choice = await resolveImportConflict({
		kind: info.kind,
		names: info.conflictingNames,
		batch: opts.batch,
		remaining: opts.remaining,
	});
	return toConflictMode(choice);
}

/** 캐릭터 팩(.zip)의 충돌을 검사하고 필요하면 사용자에게 묻는다 */
export async function resolveCharacterPackConflict(
	path: string,
	opts: { batch?: ImportConflictBatch; remaining?: number } = {},
): Promise<ImportConflictMode | null> {
	const info = await call(commands.checkCharacterPackConflicts(path), { source: "character", silent: true }).catch(() => null);
	if (!info) return "keepBoth";
	const names = info.characters.length ? info.characters : info.books;
	if (!names.length) return "keepBoth";
	const kind: ImportConflictKind = info.characters.length && info.books.length ? "pack" : info.characters.length ? "character" : "worldInfo";
	const choice = await resolveImportConflict({
		kind,
		names,
		batch: opts.batch,
		remaining: opts.remaining,
	});
	return toConflictMode(choice);
}

/** 게임 패키지(.zip / .tgame)의 충돌을 검사하고 필요하면 사용자에게 묻는다 */
export async function resolveGameConflict(
	path: string,
	opts: { batch?: ImportConflictBatch; remaining?: number } = {},
): Promise<{ mode: ImportConflictMode; existingId: string | null } | null> {
	const info = await call(commands.checkGameImportConflicts(path), { source: "game", silent: true }).catch(() => null);
	if (!info) return { mode: "keepBoth", existingId: null };
	const choice = await resolveImportConflict({
		kind: "game",
		names: [info.title],
		batch: opts.batch,
		remaining: opts.remaining,
	});
	const mode = toConflictMode(choice);
	if (!mode) return null;
	return { mode, existingId: info.existingId };
}
