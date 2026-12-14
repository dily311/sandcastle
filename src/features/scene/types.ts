export interface ActorRef {
	id: string;
	name: string;
}

export type SceneEventKind = "user" | "assistant" | "system" | "image";

export interface StorySummary {
	id: string;
	title: string;
	pinned?: boolean;
	lastLine: string;
	at: number | null;
	persona: string | null;
	people: string[];
	preset: string | null;
	profile: string | null;
	personaActor?: ActorRef | null;
	castActors?: ActorRef[];
}

export interface SceneEvent {
	story: string;
	seq: number;
	at: number;
	actor: ActorRef | null;
	kind: SceneEventKind;
	body: string;
	hidden?: boolean;
	candidateCount: number;
	chosenIndex: number;
	candidates?: string[];
	model?: string | null;
	outputTokens?: number | null;
	imagePath?: string | null;
	imageMime?: string | null;
}

export interface AddedSceneImage {
	seq: number;
	path: string;
	mime: string;
}

export interface SceneBookmark {
	story: string;
	seq: number;
	note: string | null;
}

export interface BranchNode {
	id: string;
	forkSeq: number | null;
	preview: string | null;
	children: BranchNode[];
}

export type LiveReply =
	| {
			kind: "send";
			story: string;
			requestId: string;
			actor: ActorRef;
			body: string;
	  }
	| {
			kind: "regenerate";
			story: string;
			requestId: string;
			actor: ActorRef;
			targetSeq: number;
			body: string;
	  }
	| {
			kind: "swipe";
			story: string;
			requestId: string;
			actor: ActorRef;
			targetSeq: number;
			body: string;
	  }
	| {
			kind: "continue";
			story: string;
			requestId: string;
			actor: ActorRef;
			targetSeq: number;
			base: string;
			body: string;
	  };

export type DraftStatus = "cancelled" | "failed" | "denied" | "unknown";

export interface DraftReply {
	story: string;
	actor: ActorRef;
	body: string;
	status: DraftStatus;
	error?: string;
}

export type GenerationOutcome = "completed" | DraftStatus;

export interface PersonOption {
	id: string;
	name: string;
}

export interface LibraryOption {
	id: string;
	name: string;
}

export interface ProfileOption {
	id: string;
	name: string;
	model: string;
	isDefault: boolean;
}

export interface StoryOptions {
	personas: PersonOption[];
	cast: PersonOption[];
	presets: LibraryOption[];
	profiles: ProfileOption[];
}

export interface CreateStoryInput {
	title: string;
	persona: string;
	people: string[];
	preset: string | null;
	profile: string | null;
}

export interface PromptPreviewSource {
	kind: string;
	name?: string | null;
}

export interface PromptPreviewMessage {
	role: string;
	content: string;
	token: number;
	source?: PromptPreviewSource | null;
}

export interface PromptPreview {
	messages: PromptPreviewMessage[];
}

export interface SendCallbacks {
	onDelta: (delta: string) => void;
	onDone: (outcome: GenerationOutcome, seq: string | null) => void;
}

export interface SceneEventPage {
	events: SceneEvent[];
	nextBefore: number | null;
}

export interface SceneBackend {
	listStories(): Promise<StorySummary[]>;
	createStory(input: CreateStoryInput): Promise<StorySummary>;
	loadStoryOptions(): Promise<StoryOptions>;
	loadEvents(storyId: string): Promise<SceneEvent[]>;
	loadPage?(storyId: string, before: number | null, limit: number): Promise<SceneEventPage>;
	send(storyId: string, text: string, requestId: string, callbacks: SendCallbacks): Promise<void>;
	regenerate(storyId: string, seq: number, requestId: string, callbacks: SendCallbacks): Promise<void>;
	swipeGenerate(storyId: string, seq: number, requestId: string, callbacks: SendCallbacks): Promise<void>;
	continueLast(storyId: string, seq: number, requestId: string, callbacks: SendCallbacks): Promise<void>;
	chooseCandidate(storyId: string, seq: number, index: number): Promise<void>;
	editMessage(storyId: string, seq: number, content: string): Promise<void>;
	deleteMessage(storyId: string, seq: number): Promise<void>;
	setMessageHidden(storyId: string, seq: number, hidden: boolean): Promise<void>;
	renameStory(storyId: string, title: string): Promise<void>;
	pinStory(storyId: string, pinned: boolean): Promise<void>;
	deleteStory(storyId: string): Promise<void>;
	forkAt(storyId: string, seq: number): Promise<string>;
	listBranches(storyId: string): Promise<BranchNode>;
	addImage(storyId: string, afterSeq: number | null, fileName: string, bytes: number[]): Promise<AddedSceneImage>;
	imagePath(storyId: string, seq: number): Promise<string>;
	listBookmarks(storyId: string): Promise<SceneBookmark[]>;
	addBookmark(storyId: string, seq: number, note: string | null): Promise<void>;
	removeBookmark(storyId: string, seq: number): Promise<void>;
	cancel(requestId: string): Promise<boolean>;
	previewPrompt(storyId: string): Promise<PromptPreview>;
	getPresence?(storyId: string): Promise<string[]>;
	setPresence?(storyId: string, people: string[]): Promise<void>;
	dispose?(): void;
}
