export interface FolderEntry<T> {
	name: string;
	path: string[];
	count: number;
	preview?: T;
}

export interface FolderBrowseResult<T> {
	subfolders: FolderEntry<T>[];
	directItems: T[];
}

export function splitFolderPath(folder: string | null | undefined): string[] {
	if (!folder) return [];
	return folder
		.split(/[\\/]/)
		.map((s) => s.trim())
		.filter(Boolean);
}

export function joinFolderPath(parts: string[]): string {
	return parts.map((s) => s.trim()).filter(Boolean).join("/");
}

export function browseFolder<T>(
	items: T[],
	getPath: (item: T) => string[],
	currentPath: string[],
): FolderBrowseResult<T> {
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

export function matchesAssetVersion(
	folder: string | null | undefined,
	activeVersion: string | null | undefined,
): boolean {
	const f = (folder ?? "").trim().toLowerCase();
	const v = (activeVersion ?? "").trim().toLowerCase();
	return f === v;
}
