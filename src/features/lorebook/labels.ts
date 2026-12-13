import { get } from "svelte/store";
import { _ } from "svelte-i18n";

const $_ = (key: string, values?: Record<string, string | number>) => get(_)(key, values ? { values } : undefined);

export const lorebookText = {
	untitledEntry: () => $_("chatExtra.lorebookExtra.untitledEntry"),
	deleteTitle: () => $_("chatExtra.lorebookExtra.deleteTitle"),
	deleteMsg: (name: string, count: number) => $_("chatExtra.lorebookExtra.deleteMsg", { name, count }),
	deleteConfirm: () => $_("common.delete"),
	deletedToast: () => $_("settings.more.deletedToast"),
	copySuffix: (title: string) => $_("chatExtra.lorebookExtra.copySuffix", { title }),
};
