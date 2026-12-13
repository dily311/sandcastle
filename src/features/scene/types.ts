export interface ActorRef {
	id: string;
	name: string;
}

export type SceneEventKind = "user" | "assistant" | "system";

export interface StorySummary {
	id: string;
	title: string;
	lastLine: string;
	at: number;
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
	actor: ActorRef;
	body: string;
}

export interface SendCallbacks {
	onUserEvent: (event: SceneEvent) => void;
	onStreamStart: (actor: ActorRef) => void;
	onStreamChunk: (body: string) => void;
	onStreamDone: (event: SceneEvent) => void;
}

export interface StreamHandle {
	cancel: () => void;
}

export interface SceneBackend {
	listStories(): StorySummary[];
	loadEvents(storyId: string): SceneEvent[];
	send(storyId: string, text: string, callbacks: SendCallbacks): StreamHandle;
}
