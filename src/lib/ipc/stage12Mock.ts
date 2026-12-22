import type {
	AppSettingsPatchV1_Deserialize,
	AppSettingsV1_Serialize,
	CharacterRoutineV1,
	DeleteAnnotationInputV1,
	DeleteProfileResultV1,
	DeleteRoutineInputV1,
	DeleteThreadInputV1,
	EntityAssetsInputV1_Deserialize,
	EventSwipeV1,
	GenerateActionInputV1_Deserialize,
	MarkThreadReadInputV1_Deserialize,
	PersonRecordV1_Serialize,
	ScheduleDelayedReplyInputV1_Deserialize,
	ScheduledEventV1_Serialize,
	SlashCommandSpecV1,
	SlashExecuteInputV1_Deserialize,
	SlashExecuteResultV1_Serialize,
	StoryEraSettingsV1,
	StoryRecordV1_Serialize,
	StoryThreadV1,
	SyncOAuthCompleteInputV1_Deserialize,
	SyncOAuthStartInputV1_Deserialize,
	SyncOAuthStartResultV1,
	SyncStatusV1_Serialize,
	TaskSubmitResultV1_Serialize,
	TavernExportChatJsonlInputV1_Deserialize,
	TavernExportResultV1,
	TavernImportChatJsonlInputV1_Deserialize,
	TavernImportChatJsonlResultV1,
	TimelinePageInputV1_Deserialize,
	TimelinePageV1_Serialize,
	UpdatePersonInputV1_Deserialize,
	UpdateStoryInputV1_Deserialize,
	commands,
} from "$/lib/bindings";
import { phase6Fixtures } from "./phase6Mock";

type Stage12Commands = Pick<
	typeof commands,
	| "storyUpdatePersonV1"
	| "storyUpdateV1"
	| "personSetAssetsV1"
	| "storySetAssetsV1"
	| "providerDeleteProfileV1"
	| "surfaceGetEraV1"
	| "surfaceMarkThreadReadV1"
	| "surfaceDeleteThreadV1"
	| "readAnnotationDeleteV1"
	| "scheduleListRoutinesV1"
	| "scheduleDeleteRoutineV1"
	| "storyTimelinePageV1"
	| "storyListSwipesV1"
	| "scheduleDelayedReplyV1"
	| "generateActionV1"
	| "syncOauthStartV1"
	| "syncOauthCompleteV1"
	| "appSettingsGetV1"
	| "appSettingsSetV1"
	| "appSettingsResetPromptsV1"
	| "dataResetAllV1"
	| "tavernImportChatJsonlV1"
	| "tavernExportChatJsonlV1"
	| "slashListCommandsV1"
	| "slashExecuteV1"
>;

const defaultMedia = (): AppSettingsV1_Serialize["media"] => {
	const off = () => ({ enabled: false, profileId: null, model: "" });
	return {
		translation: off(),
		translationLanguage: "Korean",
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
	memoryCompress: "Summarize the event span chronologically while preserving witness boundaries.",
	proactiveDm: "Send a natural in-character proactive check-in message.",
	handoffRecap: "Summarize the recent phone conversation concisely.",
	ghostwrite: "Write the next reply from the user persona's point of view.",
	continueReply: "Continue seamlessly from the end of the previous assistant message.",
	regenerateReply: "Write an alternative in-character response.",
	stickers: "Available stickers: {{stickers}}",
	variables: "Current story state: {{variables}}",
	cards: "Available cards: {{cards}}",
	translate: "Translate into {{language}}.",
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

export function createStage12MockHandlers(requireStoryReady: () => void): Stage12Commands {
	let settings: AppSettingsV1_Serialize = {
		language: "ko",
		theme: "sketchbook",
		colorMode: "system",
		defaultProfileId: null,
		defaultModel: null,
		proactivePollIntervalSecs: 30,
		deletePermanently: false,
		storyCards: false,
		appFontId: null,
		textFontId: null,
		monoFontId: null,
		media: defaultMedia(),
		utilityPrompts: defaultUtilityPrompts(),
	};
	let serial = 0;

	return {
		storyUpdatePersonV1: async (input: UpdatePersonInputV1_Deserialize): Promise<PersonRecordV1_Serialize> => {
			requireStoryReady();
			return mockPerson(input.id, input.name ?? input.id, input.metaJson ?? "{}");
		},
		storyUpdateV1: async (input: UpdateStoryInputV1_Deserialize): Promise<StoryRecordV1_Serialize> => {
			requireStoryReady();
			return mockStory(input.id, input.title ?? "Updated Story", input.metaJson ?? "{}");
		},
		personSetAssetsV1: async (input: EntityAssetsInputV1_Deserialize): Promise<PersonRecordV1_Serialize> => {
			requireStoryReady();
			return mockPerson(input.targetId, input.targetId, JSON.stringify({ assets: input }));
		},
		storySetAssetsV1: async (input: EntityAssetsInputV1_Deserialize): Promise<StoryRecordV1_Serialize> => {
			requireStoryReady();
			return mockStory(input.targetId, "Story", JSON.stringify({ assets: input }));
		},
		providerDeleteProfileV1: async (_profileId: string): Promise<DeleteProfileResultV1> => {
			requireStoryReady();
			return { deleted: true, disabledDueToHistory: false };
		},
		surfaceGetEraV1: async (storyId: string): Promise<StoryEraSettingsV1> => {
			requireStoryReady();
			return {
				storyId,
				eraSkin: "modern",
				customLabelsJson: "{}",
				updatedAtMs: Date.now().toString(),
			};
		},
		surfaceMarkThreadReadV1: async (input: MarkThreadReadInputV1_Deserialize): Promise<StoryThreadV1> => {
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
				createdAtMs: now,
				updatedAtMs: now,
			};
		},
		surfaceDeleteThreadV1: async (_input: DeleteThreadInputV1): Promise<null> => {
			requireStoryReady();
			return null;
		},
		readAnnotationDeleteV1: async (_input: DeleteAnnotationInputV1): Promise<null> => {
			requireStoryReady();
			return null;
		},
		scheduleListRoutinesV1: async (_storyId: string, _personId: string | null): Promise<CharacterRoutineV1[]> => {
			requireStoryReady();
			return [];
		},
		scheduleDeleteRoutineV1: async (_input: DeleteRoutineInputV1): Promise<null> => {
			requireStoryReady();
			return null;
		},
		storyTimelinePageV1: async (input: TimelinePageInputV1_Deserialize): Promise<TimelinePageV1_Serialize> => {
			requireStoryReady();
			return {
				story: mockStory(input.storyId),
				databaseId: "mock-db",
				revision: "1",
				events: [],
				hasMore: false,
				nextBeforeSeq: null,
				nextAfterSeq: null,
			};
		},
		storyListSwipesV1: async (_storyId: string, _eventSeq: string): Promise<EventSwipeV1[]> => {
			requireStoryReady();
			return [];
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
		generateActionV1: async (input: GenerateActionInputV1_Deserialize): Promise<TaskSubmitResultV1_Serialize> => {
			requireStoryReady();
			const now = Date.now().toString();
			return {
				deduplicated: false,
				task: {
					id: `mock-action-${++serial}`,
					requestId: input.requestId,
					taskType: "generate_action_v1",
					scopeKey: `story:${input.storyId}:${input.channel}`,
					specVersion: 1,
					status: "pending",
					version: "1",
					activeAttemptId: null,
					hasUnresolvedEffect: false,
					resultText: null,
					error: null,
					attempts: [],
					createdAtMs: now,
					updatedAtMs: now,
				},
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
				language: patch.language ?? settings.language,
				theme: patch.theme ?? settings.theme,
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
				proactivePollIntervalSecs: patch.proactivePollIntervalSecs ?? settings.proactivePollIntervalSecs,
				deletePermanently: patch.deletePermanently ?? settings.deletePermanently,
				storyCards: patch.storyCards ?? settings.storyCards,
				appFontId: patch.appFontId === undefined ? settings.appFontId : patch.appFontId || null,
				textFontId: patch.textFontId === undefined ? settings.textFontId : patch.textFontId || null,
				monoFontId: patch.monoFontId === undefined ? settings.monoFontId : patch.monoFontId || null,
				media: patch.media ? ({ ...settings.media, ...patch.media } as AppSettingsV1_Serialize["media"]) : settings.media,
				utilityPrompts: {
					memoryExtract: patch.utilityPrompts?.memoryExtract ?? settings.utilityPrompts.memoryExtract,
					memoryCompress: patch.utilityPrompts?.memoryCompress ?? settings.utilityPrompts.memoryCompress,
					proactiveDm: patch.utilityPrompts?.proactiveDm ?? settings.utilityPrompts.proactiveDm,
					handoffRecap: patch.utilityPrompts?.handoffRecap ?? settings.utilityPrompts.handoffRecap,
					ghostwrite: patch.utilityPrompts?.ghostwrite ?? settings.utilityPrompts.ghostwrite,
					continueReply: patch.utilityPrompts?.continueReply ?? settings.utilityPrompts.continueReply,
					regenerateReply: patch.utilityPrompts?.regenerateReply ?? settings.utilityPrompts.regenerateReply,
					stickers: patch.utilityPrompts?.stickers ?? settings.utilityPrompts.stickers,
					variables: patch.utilityPrompts?.variables ?? settings.utilityPrompts.variables,
					cards: patch.utilityPrompts?.cards ?? settings.utilityPrompts.cards,
					translate: patch.utilityPrompts?.translate ?? settings.utilityPrompts.translate,
					imagePrompt: patch.utilityPrompts?.imagePrompt ?? settings.utilityPrompts.imagePrompt,
				},
			};
			return structuredClone(settings);
		},
		appSettingsResetPromptsV1: async (): Promise<AppSettingsV1_Serialize> => {
			settings = { ...settings, utilityPrompts: defaultUtilityPrompts() };
			return structuredClone(settings);
		},
		dataResetAllV1: async () => ({ restarting: true }),
		tavernImportChatJsonlV1: async (input: TavernImportChatJsonlInputV1_Deserialize): Promise<TavernImportChatJsonlResultV1> => {
			requireStoryReady();
			return {
				storyId: input.storyId ?? `mock-imported-${++serial}`,
				importedEvents: 0,
				importedSwipes: 0,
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
