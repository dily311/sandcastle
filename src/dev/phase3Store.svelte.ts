import type {
	BindStoryLibraryInputV1_Deserialize as BindStoryLibraryInput,
	CreateStoryWithGreetingInputV1_Deserialize as CreateStoryWithGreetingInput,
	EventRecordV1_Serialize as EventRecord,
	LibraryDeleteResultV1 as LibraryDeleteResult,
	LibraryItemV1_Serialize as LibraryItem,
	LibraryKindV1 as LibraryKind,
	LibraryScopeV1 as LibraryScope,
	PromptPreviewV1 as PromptPreview,
	RegexPreviewInputV1_Deserialize as RegexPreviewInput,
	RegexPreviewResultV1 as RegexPreviewResult,
	StartGenerateInputV1_Deserialize as StartGenerateInput,
	StoryLibraryBindingV1_Serialize as StoryLibraryBinding,
	StoryTimelineV1_Serialize as StoryTimeline,
	TavernImportInputV1_Deserialize as TavernImportInput,
	TavernImportResultV1_Serialize as TavernImportResult,
	UpsertLibraryItemInputV1_Deserialize as UpsertLibraryItemInput,
} from "$/lib/bindings";
import type { TaskTransport } from "$/lib/ipc/transport";
import { normalizeOptional } from "./phase1Store.svelte";

function parseError(error: unknown): { code: string | null; message: string } {
	if (error && typeof error === "object" && "message" in error) {
		const code = "code" in error && typeof error.code === "string" ? error.code : null;
		const msg = String(error.message);
		return { code, message: code ? `${code} · ${msg}` : msg };
	}
	return { code: null, message: String(error) };
}

export function bytesToBase64(bytes: Uint8Array): string {
	let binary = "";
	const chunkSize = 0x8000;
	for (let i = 0; i < bytes.length; i += chunkSize) {
		const slice = bytes.subarray(i, i + chunkSize);
		binary += String.fromCharCode(...slice);
	}
	return btoa(binary);
}

export function createPhase3Store({ commands }: TaskTransport) {
	// Library items state
	let libraryItems = $state.raw<LibraryItem[]>([]);
	let kindFilter = $state<LibraryKind | null>(null);
	let includeDeleted = $state(false);
	let libraryBusy = $state(false);
	let libraryNotice = $state("");
	let libraryError = $state("");
	let lastDeleteResult = $state.raw<LibraryDeleteResult | null>(null);

	// Tavern import state
	let lastImportResult = $state.raw<TavernImportResult | null>(null);
	let importBusy = $state(false);
	let importNotice = $state("");
	let importError = $state("");

	// Story library binding state
	let binding = $state.raw<StoryLibraryBinding | null>(null);
	let bindingBusy = $state(false);
	let bindingNotice = $state("");
	let bindingError = $state("");

	// Story with greeting + swipe selection state
	let lastCreatedTimeline = $state.raw<StoryTimeline | null>(null);
	let lastSwipedEvent = $state.raw<EventRecord | null>(null);
	let swipeBusy = $state(false);
	let swipeNotice = $state("");
	let swipeError = $state("");

	// Regex & lint preview state
	let regexPreview = $state.raw<RegexPreviewResult | null>(null);
	let regexBusy = $state(false);
	let regexError = $state("");

	// 0-write prompt preview state
	let promptPreview = $state.raw<PromptPreview | null>(null);
	let promptPreviewBusy = $state(false);
	let promptPreviewError = $state("");

	let storyUnavailable = $state(false);

	function recordError(error: unknown): string {
		const parsed = parseError(error);
		if (parsed.code === "STORY_STORE_UNAVAILABLE") storyUnavailable = true;
		return parsed.message;
	}

	async function refreshLibrary(
		kind: LibraryKind | null = kindFilter,
		withDeleted: boolean = includeDeleted,
	): Promise<LibraryItem[]> {
		libraryBusy = true;
		libraryError = "";
		kindFilter = kind;
		includeDeleted = withDeleted;
		try {
			const list = await commands.libraryListV1(kind, withDeleted);
			storyUnavailable = false;
			libraryItems = list;
			return list;
		} catch (error) {
			libraryError = recordError(error);
			return [];
		} finally {
			libraryBusy = false;
		}
	}

	async function upsertLibraryItem(input: UpsertLibraryItemInput): Promise<LibraryItem | null> {
		libraryBusy = true;
		libraryError = "";
		libraryNotice = "";
		try {
			const saved = await commands.libraryUpsertV1({
				id: normalizeOptional(input.id),
				kind: input.kind,
				name: input.name.trim(),
				scope: input.scope,
				scopeId: normalizeOptional(input.scopeId),
				enabled: input.enabled,
				sortOrder: input.sortOrder,
				dataJson: input.dataJson,
				rawJson: normalizeOptional(input.rawJson),
			});
			storyUnavailable = false;
			libraryNotice = `Saved ${saved.kind} "${saved.name}" (${saved.id})`;
			await refreshLibrary(kindFilter, includeDeleted);
			return saved;
		} catch (error) {
			libraryError = recordError(error);
			return null;
		} finally {
			libraryBusy = false;
		}
	}

	async function softDeleteLibraryItem(id: string): Promise<LibraryDeleteResult | null> {
		libraryBusy = true;
		libraryError = "";
		libraryNotice = "";
		try {
			const result = await commands.librarySoftDeleteV1(id.trim());
			storyUnavailable = false;
			lastDeleteResult = result;
			libraryNotice = `Soft-deleted library item ${result.id}`;
			await refreshLibrary(kindFilter, includeDeleted);
			return result;
		} catch (error) {
			libraryError = recordError(error);
			return null;
		} finally {
			libraryBusy = false;
		}
	}

	async function importTavernAsset(input: TavernImportInput): Promise<TavernImportResult | null> {
		importBusy = true;
		importError = "";
		importNotice = "";
		try {
			const result = await commands.tavernImportV1({
				fileName: input.fileName.trim(),
				payloadBase64: input.payloadBase64,
				scope: input.scope ?? null,
				scopeId: normalizeOptional(input.scopeId),
			});
			storyUnavailable = false;
			lastImportResult = result;
			const parts = [`Imported ${result.detectedKind}`];
			if (result.createdPerson) parts.push(`person=${result.createdPerson.name} (${result.createdPerson.id})`);
			if (result.createdItems.length > 0) parts.push(`${result.createdItems.length} library item(s)`);
			if (result.alternateGreetingCount > 0) parts.push(`${result.alternateGreetingCount} alt greeting(s)`);
			importNotice = parts.join(" · ");
			await refreshLibrary(kindFilter, includeDeleted);
			return result;
		} catch (error) {
			importError = recordError(error);
			return null;
		} finally {
			importBusy = false;
		}
	}

	async function importTavernFile(
		file: File,
		scope: LibraryScope | null = null,
		scopeId: string | null = null,
	): Promise<TavernImportResult | null> {
		const buffer = await file.arrayBuffer();
		const payloadBase64 = bytesToBase64(new Uint8Array(buffer));
		return importTavernAsset({
			fileName: file.name,
			payloadBase64,
			scope,
			scopeId,
		});
	}

	async function getStoryBinding(storyId: string): Promise<StoryLibraryBinding | null> {
		const sid = normalizeOptional(storyId);
		if (!sid) {
			binding = null;
			return null;
		}
		bindingBusy = true;
		bindingError = "";
		try {
			const result = await commands.storyGetLibraryBindingV1(sid);
			storyUnavailable = false;
			binding = result;
			return result;
		} catch (error) {
			bindingError = recordError(error);
			return null;
		} finally {
			bindingBusy = false;
		}
	}

	async function bindStoryLibrary(input: BindStoryLibraryInput): Promise<StoryLibraryBinding | null> {
		bindingBusy = true;
		bindingError = "";
		bindingNotice = "";
		try {
			const result = await commands.storyBindLibraryV1({
				storyId: input.storyId.trim(),
				presetId: normalizeOptional(input.presetId),
				lorebookIds: input.lorebookIds.map(s => s.trim()).filter(Boolean),
			});
			storyUnavailable = false;
			binding = result;
			bindingNotice = `Bound library for ${result.storyId} (cacheEpoch=${result.cacheEpoch}, fallback=${String(result.fallbackPresetUsed)})`;
			return result;
		} catch (error) {
			bindingError = recordError(error);
			return null;
		} finally {
			bindingBusy = false;
		}
	}

	async function createStoryWithGreeting(input: CreateStoryWithGreetingInput): Promise<StoryTimeline | null> {
		swipeBusy = true;
		swipeError = "";
		swipeNotice = "";
		try {
			const timeline = await commands.storyCreateWithGreetingV1({
				story: {
					id: normalizeOptional(input.story.id),
					title: input.story.title.trim(),
					personaId: normalizeOptional(input.story.personaId),
					clockDriver: input.story.clockDriver,
					initialClockAtMs: input.story.initialClockAtMs,
					clockCapHours: input.story.clockCapHours ?? null,
					metaJson: normalizeOptional(input.story.metaJson),
				},
				characterId: input.characterId.trim(),
				audienceIds: input.audienceIds.map(s => s.trim()).filter(Boolean),
				greetingBody: input.greetingBody,
				alternateGreetings: input.alternateGreetings,
			});
			storyUnavailable = false;
			lastCreatedTimeline = timeline;
			lastSwipedEvent = timeline.events[0] ?? null;
			swipeNotice = `Created story "${timeline.story.title}" (${timeline.story.id}) with ${1 + input.alternateGreetings.filter(g => g.trim().length > 0).length} greeting swipe(s)`;
			return timeline;
		} catch (error) {
			swipeError = recordError(error);
			return null;
		} finally {
			swipeBusy = false;
		}
	}

	async function selectSwipe(storyId: string, seq: string, swipeIndex: number): Promise<EventRecord | null> {
		swipeBusy = true;
		swipeError = "";
		swipeNotice = "";
		try {
			const updated = await commands.storySelectSwipeV1(storyId.trim(), seq.trim(), swipeIndex);
			storyUnavailable = false;
			lastSwipedEvent = updated;
			swipeNotice = `Selected swipe #${swipeIndex} on ${updated.storyId} seq ${updated.seq}`;
			return updated;
		} catch (error) {
			swipeError = recordError(error);
			return null;
		} finally {
			swipeBusy = false;
		}
	}

	async function previewRegex(input: RegexPreviewInput): Promise<RegexPreviewResult | null> {
		regexBusy = true;
		regexError = "";
		try {
			const result = await commands.libraryPreviewRegexV1({
				storyId: normalizeOptional(input.storyId),
				characterName: input.characterName,
				userName: input.userName,
				placement: input.placement,
				target: input.target,
				sampleText: input.sampleText,
				applyResponseLint: input.applyResponseLint,
			});
			storyUnavailable = false;
			regexPreview = result;
			return result;
		} catch (error) {
			regexError = recordError(error);
			return null;
		} finally {
			regexBusy = false;
		}
	}

	async function previewPrompt(input: StartGenerateInput): Promise<PromptPreview | null> {
		promptPreviewBusy = true;
		promptPreviewError = "";
		try {
			const result = await commands.generatePreviewPromptV1({
				requestId: input.requestId.trim() || `preview-${Date.now()}`,
				storyId: input.storyId.trim(),
				channel: input.channel.trim(),
				profileId: input.profileId.trim(),
				modelOverride: normalizeOptional(input.modelOverride),
				speakerIds: input.speakerIds.map(s => s.trim()).filter(Boolean),
				audienceIds: input.audienceIds.map(s => s.trim()).filter(Boolean),
				userMessageBody: normalizeOptional(input.userMessageBody),
				userActorId: normalizeOptional(input.userActorId),
				groupSecretFilter: input.groupSecretFilter,
				temperatureMilli: input.temperatureMilli ?? null,
				thinkingLevel: normalizeOptional(input.thinkingLevel),
			});
			storyUnavailable = false;
			promptPreview = result;
			return result;
		} catch (error) {
			promptPreviewError = recordError(error);
			return null;
		} finally {
			promptPreviewBusy = false;
		}
	}

	return {
		get storyUnavailable() { return storyUnavailable; },

		get libraryItems() { return libraryItems; },
		get kindFilter() { return kindFilter; },
		set kindFilter(v: LibraryKind | null) { kindFilter = v; },
		get includeDeleted() { return includeDeleted; },
		set includeDeleted(v: boolean) { includeDeleted = v; },
		get libraryBusy() { return libraryBusy; },
		get libraryNotice() { return libraryNotice; },
		get libraryError() { return libraryError; },
		get lastDeleteResult() { return lastDeleteResult; },

		get lastImportResult() { return lastImportResult; },
		get importBusy() { return importBusy; },
		get importNotice() { return importNotice; },
		get importError() { return importError; },

		get binding() { return binding; },
		get bindingBusy() { return bindingBusy; },
		get bindingNotice() { return bindingNotice; },
		get bindingError() { return bindingError; },

		get lastCreatedTimeline() { return lastCreatedTimeline; },
		get lastSwipedEvent() { return lastSwipedEvent; },
		get swipeBusy() { return swipeBusy; },
		get swipeNotice() { return swipeNotice; },
		get swipeError() { return swipeError; },

		get regexPreview() { return regexPreview; },
		get regexBusy() { return regexBusy; },
		get regexError() { return regexError; },

		get promptPreview() { return promptPreview; },
		get promptPreviewBusy() { return promptPreviewBusy; },
		get promptPreviewError() { return promptPreviewError; },

		refreshLibrary,
		upsertLibraryItem,
		softDeleteLibraryItem,
		importTavernAsset,
		importTavernFile,
		getStoryBinding,
		bindStoryLibrary,
		createStoryWithGreeting,
		selectSwipe,
		previewRegex,
		previewPrompt,
	};
}

export type Phase3Store = ReturnType<typeof createPhase3Store>;
