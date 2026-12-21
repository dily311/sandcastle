import type {
	NotifyFocusInputV1_Deserialize,
	NotifyPermissionStatusV1,
	NotifyPreviewResultV1_Serialize,
	NotifySettingsV1_Deserialize,
	NotifySettingsV1_Serialize,
	NotifyTestInputV1_Deserialize,
	commands,
} from "$/lib/bindings";

export const defaultNotifySettings: NotifySettingsV1_Serialize = {
	enabled: true,
	disguiseMode: false,
	disguiseTitle: "",
	disguiseBody: "",
	disguiseIconPath: null,
	soundMode: "default",
	kinds: {
		reply: true,
		proactive: true,
		task: true,
		failure: true,
		sync: true,
	},
	quietHours: {
		enabled: false,
		start: "23:00",
		end: "07:00",
	},
	language: "ko",
};

type NotifyCommands = Pick<
	typeof commands,
	| "notifyGetSettingsV1"
	| "notifySetSettingsV1"
	| "notifySetFocusV1"
	| "notifyRequestPermissionV1"
	| "notifySendTestV1"
>;

function neutralDefaults(language: string): { title: string; body: string } {
	if (language === "en") {
		return { title: "System", body: "You have a new update." };
	}
	return { title: "시스템", body: "새 업데이트가 있습니다." };
}

function mergeSettings(
	current: NotifySettingsV1_Serialize,
	input: NotifySettingsV1_Deserialize,
): NotifySettingsV1_Serialize {
	return {
		enabled: input.enabled ?? current.enabled,
		disguiseMode: input.disguiseMode ?? current.disguiseMode,
		disguiseTitle: input.disguiseTitle ?? current.disguiseTitle,
		disguiseBody: input.disguiseBody ?? current.disguiseBody,
		disguiseIconPath: input.disguiseIconPath === undefined ? current.disguiseIconPath : input.disguiseIconPath,
		soundMode: input.soundMode ?? current.soundMode,
		kinds: {
			reply: input.kinds?.reply ?? current.kinds.reply,
			proactive: input.kinds?.proactive ?? current.kinds.proactive,
			task: input.kinds?.task ?? current.kinds.task,
			failure: input.kinds?.failure ?? current.kinds.failure,
			sync: input.kinds?.sync ?? current.kinds.sync,
		},
		quietHours: {
			enabled: input.quietHours?.enabled ?? current.quietHours.enabled,
			start: input.quietHours?.start ?? current.quietHours.start,
			end: input.quietHours?.end ?? current.quietHours.end,
		},
		language: input.language ?? current.language,
	};
}

export function createNotifyMockHandlers(): NotifyCommands {
	let settings: NotifySettingsV1_Serialize = structuredClone(defaultNotifySettings);
	let focus = { visible: true, storyId: null as string | null, channel: null as string | null };

	return {
		notifyGetSettingsV1: async () => structuredClone(settings),
		notifySetSettingsV1: async (input: NotifySettingsV1_Deserialize) => {
			settings = mergeSettings(settings, input);
			return structuredClone(settings);
		},
		notifySetFocusV1: async (input: NotifyFocusInputV1_Deserialize) => {
			focus = {
				visible: input.visible,
				storyId: input.storyId ?? null,
				channel: input.channel ?? null,
			};
			void focus;
			return null;
		},
		notifyRequestPermissionV1: async (): Promise<NotifyPermissionStatusV1> => ({
			granted: true,
			platform: "mock",
		}),
		notifySendTestV1: async (input: NotifyTestInputV1_Deserialize): Promise<NotifyPreviewResultV1_Serialize> => {
			const disguised = input.disguiseModeOverride ?? settings.disguiseMode;
			const fallback = neutralDefaults(settings.language);
			if (disguised) {
				return {
					title: settings.disguiseTitle.trim() || fallback.title,
					body: settings.disguiseBody.trim() || fallback.body,
					disguised: true,
					circleIcon: false,
					iconPath: settings.disguiseIconPath?.trim() || null,
					silent: settings.soundMode === "mute",
					dispatched: settings.enabled,
					platform: "mock",
				};
			}
			return {
				title: input.characterName?.trim() || "Yuna",
				body: input.sampleMessage?.trim() || (settings.language === "en" ? "Hey, free for a quick chat?" : "오늘 저녁에 잠깐 시간 돼?"),
				disguised: false,
				circleIcon: true,
				iconPath: input.characterAvatarPath?.trim() || null,
				silent: settings.soundMode === "mute",
				dispatched: settings.enabled,
				platform: "mock",
			};
		},
	};
}
