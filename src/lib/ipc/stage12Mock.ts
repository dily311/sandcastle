import { validDateFormat } from "$/ui/dateFormat.svelte";
import type {
	AppSettingsPatchV1_Deserialize,
	AppSettingsV1_Serialize,
	CharacterRoutineV1,
	DeleteRoutineInputV1,
	EntityAssetsInputV1_Deserialize,
	MarkThreadReadInputV1_Deserialize,
	PersonRecordV1_Serialize,
	ScheduleDelayedReplyInputV1_Deserialize,
	ScheduledEventV1_Serialize,
	SlashCommandSpecV1,
	SlashExecuteInputV1_Deserialize,
	SlashExecuteResultV1_Serialize,
	StoryEraSettingsV1,
	StoryRecordV1_Serialize,
	StoryThreadV1_Serialize,
	SyncOAuthCompleteInputV1_Deserialize,
	SyncOAuthStartInputV1_Deserialize,
	SyncOAuthStartResultV1,
	SyncStatusV1_Serialize,
	TavernExportChatJsonlInputV1_Deserialize,
	TavernExportResultV1,
	TavernImportChatJsonlInputV1_Deserialize,
	TavernImportChatJsonlResultV1_Serialize,
	UpdatePersonInputV1_Deserialize,
	UpdateStoryInputV1_Deserialize,
	commands,
} from "$/lib/bindings";
import { phase6Fixtures } from "./phase6Mock";

type Stage12Commands = Pick<
	typeof commands,
	| "surfaceGetEraV1"
	| "surfaceMarkThreadReadV1"
	| "scheduleListRoutinesV1"
	| "scheduleDeleteRoutineV1"
	| "scheduleDelayedReplyV1"
	| "syncOauthStartV1"
	| "syncOauthCompleteV1"
	| "appSettingsGetV1"
	| "appSettingsSetV1"
	| "promptFormatsV1"
	| "dataResetAllV1"
	| "tavernImportChatJsonlV1"
	| "tavernPreviewChatJsonlV1"
	| "tavernReplaceChatJsonlV1"
	| "tavernExportChatJsonlV1"
	| "slashListCommandsV1"
	| "slashExecuteV1"
>;

const defaultMedia = (): AppSettingsV1_Serialize["media"] => {
	const off = () => ({ enabled: false, profileId: null, model: "" });
	return {
		translation: off(),
		translationLanguage: "Korean",
		inputLanguage: "English",
		speech: off(),
		voice: "Kore",
		image: off(),
		imageStyle: "",
		imageNegative: "",
		imageWidth: 832,
		imageHeight: 1216,
	};
};

const defaultUtilityPrompts = () => ({
	memoryExtract: "Extract durable facts and witness boundaries as valid JSON.",
	memoryQuery: "List English words that find the memories the last entry is about.",
	memoryCompress: "Summarize the event span chronologically while preserving witness boundaries.",
	recall: "Hesitate naturally and end with <recall>search words</recall> when unsure of the past.",
	notes: "End with at most 2 <note kind=\"turn\" key=\"key\">note</note> tags when important context changes.",
	bgm: "Scenes with music:\n{{bgm}}\nEnd with <bgm>label</bgm> when the mood turns into one of them.",
	proactiveDm: "Send a natural in-character proactive check-in message.",
	author: "You are the author.",
	speakers: "Write [Name|mood]: words.",
	narratorOmniscient: "Tell the story as a narrator.",
	narratorLimited: "Tell the story as a narrator.",
	narratorObserver: "Tell the story as a narrator.",
	narratorFirstPerson: "Tell the story as a narrator.",
	handoffRecap: "Summarize the recent phone conversation concisely.",
	ghostwrite: "Write the next reply from the user persona's point of view.",
	continueReply: "Continue seamlessly from the end of the previous assistant message.",
	regenerateReply: "Write an alternative in-character response.",
	stickers: "Available stickers: {{stickers}}",
	variables: "Current story state: {{variables}}",
	cards: "Available cards: {{cards}}",
	translate: "Translate into {{language}}.",
	chapterSummary: "Summarize this chapter in {{language}}.",
	aside: "Do what the message asks.",
	agent: "Answer about the story, apart from it.",
	routine: "Write a week as JSON in {{language}}.",
	phoneProfile: "Write a profile as JSON in {{language}}.",
	phoneFeed: "Write feed posts, comments, and likes as JSON in {{language}}.",
	call: "Write only what is said aloud.",
	gameScene: "The scene is {{title}}. {{brief}}",
	stageDirection: "Stage these entries as JSON with {{people}} and {{backgrounds}}.",
	transfer: "Money can be sent.",
	imagePrompt: "Describe the scene as an image prompt.",
});

function mockPerson(id: string, name = id, metaJson = "{}"): PersonRecordV1_Serialize {
	const now = Date.now().toString();
	return {
		id,
		kind: "character",
		name,
		cardJson: "{}",
		metaJson,
		deletedAtMs: null,
		createdAtMs: now,
		updatedAtMs: now,
	};
}

function mockStory(id: string, title = "Mock Story", metaJson = "{}"): StoryRecordV1_Serialize {
	const now = Date.now().toString();
	return {
		id,
		title,
		parentId: null,
		forkSeq: null,
		forkRevision: null,
		personaId: null,
		clock: {
			storyId: id,
			driver: "manual",
			storedClockAtMs: now,
			anchorRealAtMs: null,
			paused: false,
			storyCapHours: null,
			effectiveClockAtMs: now,
			capExceeded: false,
		},
		cacheEpoch: "1",
		metaJson,
		deletedAtMs: null,
		purged: false,
		createdAtMs: now,
		updatedAtMs: now,
	};
}

export function createStage12MockHandlers(requireStoryReady: () => void, stories: () => Promise<StoryRecordV1_Serialize[]>): Stage12Commands {
	let settings: AppSettingsV1_Serialize = {
		music: { autoplayInStory: true, allowYoutubeEmbed: false, volume: 60, muted: false, fadeMs: 800, duckPercent: 20, onLeaveStory: "pause", alwaysShown: false },
		language: "ko",
		dateFormat: "",
		theme: "butter",
		themePicture: true,
		disguiseTheme: "kakao",
		textLook: { size: null, width: null, line: null, serif: false },
		messageLook: { style: "theme", characterFace: "circle", personaFace: "circle", showTime: true, showNumber: true, showTokens: false, speech: "plain", names: "plain" },
		reasoning: { formats: {} },
		externalMedia: false,
		statusPlace: "top",
		noticePlace: "bottom",
		windowFrame: false,
		colorMode: "system",
		defaultProfileId: null,
		defaultModel: null,
		defaultPersonaId: null,
		proactivePollIntervalSecs: 30,
		deletePermanently: false,
		storyCards: false,
		gameEnabled: false,
		memoryAutoExtract: false,
		memoryExtractEvery: 30,
		memoryModel: { profileId: "prof-fake-default", model: "" },
		chapterRecent: 8,
		appFontId: null,
		textFontId: null,
		monoFontId: null,
		media: defaultMedia(),
		utilityPrompts: defaultUtilityPrompts(),
	};
	let serial = 0;

	return {
		surfaceGetEraV1: async (storyId: string): Promise<StoryEraSettingsV1> => {
			requireStoryReady();
			return {
				storyId,
				eraSkin: "modern",
				customLabelsJson: "{}",
				updatedAtMs: Date.now().toString(),
			};
		},
		surfaceMarkThreadReadV1: async (input: MarkThreadReadInputV1_Deserialize): Promise<StoryThreadV1_Serialize> => {
			requireStoryReady();
			const now = Date.now().toString();
			return {
				id: input.threadId,
				storyId: input.storyId,
				channel: "dm:mock",
				surfaceKind: "dm",
				title: "Mock Thread",
				participantIds: [input.viewerId],
				muted: false,
				unreadCount: 0,
				lastReadSeq: input.lastReadSeq ?? "0",
				lastMessage: null,
				createdAtMs: now,
				updatedAtMs: now,
			};
		},
		scheduleListRoutinesV1: async (_storyId: string, _personId: string | null): Promise<CharacterRoutineV1[]> => {
			requireStoryReady();
			return [];
		},
		scheduleDeleteRoutineV1: async (_input: DeleteRoutineInputV1): Promise<null> => {
			requireStoryReady();
			return null;
		},
		scheduleDelayedReplyV1: async (input: ScheduleDelayedReplyInputV1_Deserialize): Promise<ScheduledEventV1_Serialize> => {
			requireStoryReady();
			const now = Date.now().toString();
			return {
				id: `mock-sched-${++serial}`,
				storyId: input.storyId,
				channel: input.channel,
				kind: "delayed_reply",
				actorId: input.actorId,
				audienceIds: input.audienceIds,
				profileId: input.profileId,
				modelOverride: input.modelOverride ?? null,
				dueAtMs: input.realDueAtMs,
				realDueAtMs: input.realDueAtMs,
				status: "pending",
				triggerReason: "scheduled_reply_at",
				taskId: null,
				deliveredEventSeq: null,
				nudgeCount: 0,
				createdAtMs: now,
				updatedAtMs: now,
			};
		},
		syncOauthStartV1: async (input: SyncOAuthStartInputV1_Deserialize): Promise<SyncOAuthStartResultV1> => {
			requireStoryReady();
			const state = `mock-state-${++serial}`;
			const redirectUri = input.redirectUri ?? "http://127.0.0.1:43210/callback";
			return {
				sessionId: `mock-oauth-${serial}`,
				authUrl: `https://accounts.google.com/o/oauth2/v2/auth?client_id=${encodeURIComponent(input.clientId)}&state=${state}`,
				state,
				redirectUri,
				loopbackActive: !input.redirectUri,
			};
		},
		syncOauthCompleteV1: async (_input: SyncOAuthCompleteInputV1_Deserialize): Promise<SyncStatusV1_Serialize> => {
			requireStoryReady();
			return structuredClone({
				...phase6Fixtures.syncStatus,
				targetKind: "google_drive",
				hasDriveToken: true,
			});
		},
		appSettingsGetV1: async (): Promise<AppSettingsV1_Serialize> => structuredClone(settings),
		appSettingsSetV1: async (patch: AppSettingsPatchV1_Deserialize): Promise<AppSettingsV1_Serialize> => {
			settings = {
				music: { ...settings.music, ...patch.music },
				language: patch.language ?? settings.language,
				dateFormat: typeof patch.dateFormat === "string" && validDateFormat(patch.dateFormat) ? patch.dateFormat.trim() : settings.dateFormat,
				theme: patch.theme ?? settings.theme,
				themePicture: patch.themePicture ?? settings.themePicture,
				disguiseTheme: patch.disguiseTheme || settings.disguiseTheme,
				textLook: patch.textLook ? { size: null, width: null, line: null, serif: false, ...patch.textLook } : settings.textLook,
				messageLook: { ...settings.messageLook, ...patch.messageLook },
				reasoning: patch.reasoning ? { formats: Object.fromEntries(Object.entries(patch.reasoning.formats ?? {}).map(([model, f]) => [model, { open: "", close: "", ...f }])) } : settings.reasoning,
				colorMode: patch.colorMode ?? settings.colorMode,
				defaultProfileId: patch.clearDefaultProfile
					? null
					: patch.defaultProfileId === undefined
						? settings.defaultProfileId
						: patch.defaultProfileId,
				defaultModel: patch.clearDefaultModel
					? null
					: patch.defaultModel === undefined
						? settings.defaultModel
						: patch.defaultModel,
				defaultPersonaId: patch.defaultPersonaId === undefined ? settings.defaultPersonaId : patch.defaultPersonaId || null,
				proactivePollIntervalSecs: patch.proactivePollIntervalSecs ?? settings.proactivePollIntervalSecs,
				deletePermanently: patch.deletePermanently ?? settings.deletePermanently,
				storyCards: patch.storyCards ?? settings.storyCards,
				gameEnabled: patch.gameEnabled ?? settings.gameEnabled,
				externalMedia: patch.externalMedia ?? settings.externalMedia,
				statusPlace: patch.statusPlace ?? settings.statusPlace,
				noticePlace: patch.noticePlace ?? settings.noticePlace,
				windowFrame: patch.windowFrame ?? settings.windowFrame,
				memoryAutoExtract: patch.memoryAutoExtract ?? settings.memoryAutoExtract,
				memoryExtractEvery: Math.min(200, Math.max(5, Math.round(patch.memoryExtractEvery ?? settings.memoryExtractEvery))),
				memoryModel: patch.memoryModel ? (patch.memoryModel.profileId ? { profileId: patch.memoryModel.profileId, model: patch.memoryModel.model ?? "" } : null) : settings.memoryModel,
				chapterRecent: Math.min(10, Math.max(5, patch.chapterRecent ?? settings.chapterRecent)),
				appFontId: patch.appFontId === undefined ? settings.appFontId : patch.appFontId || null,
				textFontId: patch.textFontId === undefined ? settings.textFontId : patch.textFontId || null,
				monoFontId: patch.monoFontId === undefined ? settings.monoFontId : patch.monoFontId || null,
				media: patch.media ? ({ ...settings.media, ...patch.media } as AppSettingsV1_Serialize["media"]) : settings.media,
				utilityPrompts: Object.fromEntries(
					Object.entries(settings.utilityPrompts).map(([name, now]) => {
						const key = name as keyof AppSettingsV1_Serialize["utilityPrompts"];
						const text = patch.utilityPrompts?.[key];
						return [key, text == null ? now : text.trim() ? text : defaultUtilityPrompts()[key]];
					}),
				) as AppSettingsV1_Serialize["utilityPrompts"],
			};
			return structuredClone(settings);
		},
		promptFormatsV1: async () => ({ memoryExtract: "Return only one JSON object.", memoryCompress: "Return only one JSON object {title:string,summary:string}." }),
		dataResetAllV1: async () => ({ restarting: true }),
		tavernPreviewChatJsonlV1: async input => ({ fingerprint: "mock-chat-fingerprint", matches: (await stories()).filter(story=>story.title===input.title).map(story=>({ id:story.id,name:story.title,updatedAtMs:story.updatedAtMs,chatReplaceToken:`mock-${story.id}-${story.updatedAtMs}` })) }),
		tavernReplaceChatJsonlV1: async ({input,fingerprint,target}) => {
			requireStoryReady();
			if (fingerprint!=="mock-chat-fingerprint" || !target.chatReplaceToken || input.title!==target.name) throw new Error("VALIDATION_ERROR");
			return { storyId:`mock-imported-${++serial}`,importedEvents:0,importedSwipes:0,warnings:["Previous version retained."] };
		},
		tavernImportChatJsonlV1: async (input: TavernImportChatJsonlInputV1_Deserialize): Promise<TavernImportChatJsonlResultV1_Serialize> => {
			requireStoryReady();
			if (input.storyId) throw new Error("Existing story import is not allowed");
			return {
				storyId: `mock-imported-${++serial}`,
				importedEvents: 0,
				importedSwipes: 0,
				warnings: input.personaId && input.characterId ? [] : ["Missing person: imported with a marked placeholder."],
			};
		},
		tavernExportChatJsonlV1: async (input: TavernExportChatJsonlInputV1_Deserialize): Promise<TavernExportResultV1> => {
			requireStoryReady();
			return {
				fileName: `${input.storyId}.jsonl`,
				mimeType: "application/x-ndjson",
				payloadBase64: "",
				sizeBytes: 0,
			};
		},
		slashListCommandsV1: async (): Promise<SlashCommandSpecV1[]> => [
			{ name: "help", aliases: ["?"], usage: "/help [command]", description: "List slash commands" },
		],
		slashExecuteV1: async (input: SlashExecuteInputV1_Deserialize): Promise<SlashExecuteResultV1_Serialize> => {
			requireStoryReady();
			return {
				command: input.input.trim().split(/\s+/)[0]?.replace(/^\//, "") ?? "",
				handled: input.input.trim().startsWith("/"),
				message: "Mock slash executed",
				createdEvent: null,
				submittedTask: null,
				dataJson: null,
			};
		},
	};
}
