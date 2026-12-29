/**
 * Active client-local storage namespace prefix.
 * - Local mode: "" (exact backwards compatibility with all existing localStorage keys)
 * - Remote mode: "remote:<storyDatabaseId>:" (isolates drafts, reading places,
 *   appearance, LAST_STORY, and slash globals per remote host story database).
 */
let activeNamespace = "";

export function getStorageNamespace(): string {
	return activeNamespace;
}

export function setStorageNamespace(prefix: string): void {
	activeNamespace = prefix;
}

export function storageNamespaceForRemote(storyDatabaseId: string): string {
	return `remote:${storyDatabaseId}:`;
}

export function namespacedKey(key: string): string {
	return activeNamespace ? `${activeNamespace}${key}` : key;
}
