import { t, type TextKey } from "$/i18n/index.svelte";
import type { IconName } from "$/ui/icons";
import type { TaskTransport } from "$/lib/ipc/transport";
import { platformOf } from "./music";
import { insideOf, settingsTabs, type SettingsTab } from "./router.svelte";

export const settingGroups: { title: TextKey; tabs: SettingsTab[] }[] = [
	{ title: "settings.group.app", tabs: ["general", "theme", "keys"] },
	{ title: "settings.group.ai", tabs: ["providers", "presets", "budget"] },
	{ title: "settings.group.features", tabs: ["chat", "music", "phone", "shimeji"] },
	{ title: "settings.group.manage", tabs: ["sync", "link", "data"] },
];
export const settingIcons: Record<SettingsTab, IconName> = { general: "settings", theme: "theme", keys: "keyboard", providers: "cloud", presets: "manage", regex: "regex", budget: "budget", chat: "stories", cards: "card", status: "status", quick: "bolt", styles: "image", music: "music", phone: "phone", shimeji: "smile", stickers: "smile", sync: "refresh", link: "cast", data: "folder" };
const says = (id: SettingsTab, words: string) => `${t(`settings.${id}`)} ${t(`settings.${id}.words`)}`.toLocaleLowerCase().includes(words);
/** Whether a section is about these words, or opens a page that is. */
export const settingMatches = (id: SettingsTab, words: string) => [id, ...settingsTabs.filter(x => insideOf[x] === id)].some(x => says(x, words));
/** Every page of the settings that is about these words, also those inside another. */
export const settingsAbout = (words: string) => settingsTabs.filter(id => says(id, words));

/** Native, local Windows device feature; never offered via remote or browser preview. */
export const settingAvailable = (id: SettingsTab, transport: Pick<TaskTransport, "window" | "remote">) => id !== "shimeji" || Boolean(transport.window && !transport.remote && platformOf() === "windows");
