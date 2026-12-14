import type { AppSetting_Serialize as AppSetting } from "$/ipc/bindings";
import { getAppLocale } from "$/lib/utils/i18n";
import { call, commands } from "$shared/ipc/client";

export type { AppSetting };

export type TypingStyle = "blink" | "bounce" | "none" | "image";

export interface TypingSetting {
	style: TypingStyle;
	text: string;
	image: string | null;
}

const FALLBACK: AppSetting = {
	language: "ko",
	selectedPreset: "",
	sendOnEnter: true,
	allowExternalMedia: false,
	selectedApiProfile: null,
	selectedModel: null,
	reasoningEffort: null,
	selectedCharacterId: null,
	selectedPersonaId: "",
	checkUpdatesOnStart: false,
	aiCallLog: false,
	typing: { style: "blink", text: "", image: null },
	time: { defaultDriver: "realtime", clockCapHours: 24, narrativeStepSeconds: 60 },
};

export function readTypingSetting(raw: unknown): TypingSetting {
	if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
		return { style: "blink", text: "", image: null };
	}
	const r = raw as Record<string, unknown>;
	const style =
		r.style === "blink" || r.style === "bounce" || r.style === "none" || r.style === "image" ? r.style : "blink";
	const text = typeof r.text === "string" ? r.text : "";
	const image = typeof r.image === "string" && r.image ? r.image : null;
	return { style, text, image };
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
	return typeof v === "object" && v !== null && !Array.isArray(v);
}

class AppSettingStore {
	value = $state<AppSetting | null>(null);
	private loading: Promise<void> | null = null;

	load(force = false) {
		if (force) this.loading = null;
		this.loading ??= call(commands.getAppSetting(), { source: "settings", silent: true })
			.then((v) => {
				if (isPlainObject(v)) {
					this.value = { ...FALLBACK, ...(v as Partial<AppSetting>) };
				} else {
					this.value = { ...FALLBACK, language: getAppLocale() };
				}
			})
			.catch(() => {
				this.loading = null;
				if (!this.value) this.value = { ...FALLBACK, language: getAppLocale() };
			});
		return this.loading;
	}

	async update(patch: Partial<AppSetting>) {
		if ("selectedApiProfile" in patch && patch.selectedApiProfile !== this.value?.selectedApiProfile) {
			patch = { selectedModel: null, reasoningEffort: null, ...patch };
		}
		if (this.value && patch.allowExternalMedia === undefined) {
			this.value = { ...this.value, ...patch };
		}
		const saved = await call(commands.updateAppSetting(patch), { source: "settings" });
		if (isPlainObject(saved)) {
			this.value = { ...FALLBACK, ...(saved as Partial<AppSetting>) };
		}
	}

	reset() {
		this.value = null;
		this.loading = null;
	}

	get sendOnEnter() {
		return this.value?.sendOnEnter ?? true;
	}
}

export const appSetting = new AppSettingStore();
