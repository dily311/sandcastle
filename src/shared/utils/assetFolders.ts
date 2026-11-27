export interface FolderEntry<T> {
	/** 현재 계층의 폴더 이름 (예: "v2", "Aria") */
	name: string;
	/** 루트로부터의 전체 경로 세그먼트 (예: ["v2"] 또는 ["v2", "summer"]) */
	path: string[];
	/** 이 폴더 및 하위 폴더에 들어 있는 전체 항목 수 */
	count: number;
	/** 폴더 카드 미리보기용 첫 항목 */
	preview?: T;
}

export interface FolderBrowseResult<T> {
	subfolders: FolderEntry<T>[];
	directItems: T[];
}

/** `"v2/summer"` → `["v2", "summer"]`, `""` → `[]` */
export function splitFolderPath(folder: string | null | undefined): string[] {
	if (!folder) return [];
	return folder
		.split(/[\\/]/)
		.map((s) => s.trim())
		.filter(Boolean);
}

/** 경로 세그먼트를 저장·비교용 문자열로 합친다 (`["v2", "summer"]` → `"v2/summer"`) */
export function joinFolderPath(parts: string[]): string {
	return parts.map((s) => s.trim()).filter(Boolean).join("/");
}

/**
 * 항목 목록을 현재 폴더(`currentPath`) 기준으로
 * - 바로 아래 하위 폴더(`subfolders`)
 * - 현재 폴더에 직접 들어 있는 항목(`directItems`)
 * 으로 나눈다.
 */
export function browseFolder<T>(items: T[], getPath: (item: T) => string[], currentPath: string[]): FolderBrowseResult<T> {
	const directItems: T[] = [];
	const folderMap = new Map<string, FolderEntry<T>>();
	const prefix = currentPath.map((s) => s.toLowerCase());

	for (const item of items) {
		const segments = getPath(item);
		if (segments.length < prefix.length) continue;
		let matchesPrefix = true;
		for (let i = 0; i < prefix.length; i++) {
			if (segments[i].toLowerCase() !== prefix[i]) {
				matchesPrefix = false;
				break;
			}
		}
		if (!matchesPrefix) continue;

		if (segments.length === prefix.length) {
			directItems.push(item);
			continue;
		}

		const childName = segments[prefix.length];
		const childKey = childName.toLowerCase();
		const existing = folderMap.get(childKey);
		if (existing) {
			existing.count += 1;
		} else {
			folderMap.set(childKey, {
				name: childName,
				path: [...currentPath, childName],
				count: 1,
				preview: item,
			});
		}
	}

	const subfolders = [...folderMap.values()].sort((a, b) => a.name.localeCompare(b.name, "ko", { numeric: true }));
	return { subfolders, directItems };
}

/**
 * 항목의 폴더가 선택된 에셋 버전과 일치하는지 판별한다.
 * - `activeVersion`이 비어 있으면 기본(루트 `""`)만 사용
 * - `activeVersion`이 있으면 해당 폴더와 일치하는 에셋만 사용
 */
export function matchesAssetVersion(folder: string | null | undefined, activeVersion: string | null | undefined): boolean {
	const f = (folder ?? "").trim().toLowerCase();
	const v = (activeVersion ?? "").trim().toLowerCase();
	return f === v;
}
