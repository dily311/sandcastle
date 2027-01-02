import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { AppWindow } from "$/app/frame.svelte";
import { commands, events } from "$/lib/bindings";
import type { NotifyOpenPayloadV1_Serialize as NotifyOpen } from "$/lib/bindings";
import type { LinkPeerKindV1, LinkRoleV1 } from "$/lib/bindings";

export type RemoteConnectionState = "connected" | "reconnecting" | "disconnected";

export interface RemoteStoryEvent {
	kind: "storyChanged" | "visibilityChanged" | "restoreChanged";
	visibilityEpoch: string;
	restoreGeneration: string;
}

export interface RemoteSessionInfo {
	mode: "app" | "browser";
	hostId?: string;
	hostName: string;
	hostDeviceId: string;
	storyDatabaseId: string;
	role: LinkRoleV1;
	peerKind: LinkPeerKindV1;
	restoreGeneration: string;
	visibilityEpoch: string;
	viewPort: number;
}

export interface TaskTransport {
	/** The host session alone polls scheduled messages. */
	remote?: boolean;
	/** Active remote session metadata when running in Mode B. */
	remoteInfo?: RemoteSessionInfo;
	commands: typeof commands;
	events: {
		taskEvent: Pick<typeof events.taskEvent, "listen">;
		archiveProgressV1?: Pick<typeof events.archiveProgressV1, "listen">;
		epubProgressV1?: Pick<typeof events.epubProgressV1, "listen">;
		/** The native YouTube player of this device. */
		musicYtState?: Pick<typeof events.musicYtState, "listen">;
		storyEvent?: { listen: (cb: (event: { payload: RemoteStoryEvent }) => void) => Promise<() => void> };
		connectionState?: { listen: (cb: (state: RemoteConnectionState) => void) => Promise<() => void> };
	};
	/** A notification was pressed. */
	onOpen?: (cb: (target: NotifyOpen) => void) => Promise<() => void>;
	/** Only where the app has a window of its own. */
	window?: AppWindow;
	/** Releases underlying remote streams and timers when the mounted app is destroyed. */
	dispose?: () => void;
}

export function createTauriTransport(): TaskTransport {
	return {
		commands,
		events: { ...events, storyEvent: { listen: cb => listen<RemoteStoryEvent>("link://story-event", cb) } },
		onOpen: cb => listen<NotifyOpen>("notify:open", e => cb(e.payload)), window: /Android/.test(navigator.userAgent) ? undefined : desktopWindow() };
}
function desktopWindow(): AppWindow {
	const own = getCurrentWindow();
	return {
		framed: () => own.isDecorated(),
		maximized: () => own.isMaximized(),
		minimize: () => own.minimize(),
		toggleMaximize: () => own.toggleMaximize(),
		close: () => own.close(),
		onResized: cb => own.onResized(cb),
	};
}
