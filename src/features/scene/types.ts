export interface ActorRef {
	id: string;
	name: string;
}

export type SceneEventKind = "user" | "assistant" | "system";

export interface StorySummary {
	id: string;
	title: string;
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
}

export interface LiveReply {
	story: string;
	requestId: string;
	actor: ActorRef;
	body: string;
}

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

export interface PromptPreviewMessage {
	role: string;
	content: string;
	token: number;
}

export interface PromptPreview {
	messages: PromptPreviewMessage[];
}

export interface SendCallbacks {
	onDelta: (delta: string) => void;
	onDone: (outcome: GenerationOutcome, seq: string | null) => void;
}

export interface SceneBackend {
	listStories(): Promise<StorySummary[]>;
	createStory(input: CreateStoryInput): Promise<StorySummary>;
	loadStoryOptions(): Promise<StoryOptions>;
	loadEvents(storyId: string): Promise<SceneEvent[]>;
	send(storyId: string, text: string, requestId: string, callbacks: SendCallbacks): Promise<void>;
	cancel(requestId: string): Promise<boolean>;
	previewPrompt(storyId: string): Promise<PromptPreview>;
	dispose?(): void;
}
