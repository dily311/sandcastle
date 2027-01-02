import { listen } from "@tauri-apps/api/event";
import type {
	ArchiveProgressV1,
	IpcErrorV1,
	LinkPeerKindV1,
	LinkRoleV1,
	MusicSettingsV1_Serialize as MusicSettings,
	PromptFormatsV1,
	TaskEventV1_Serialize as TaskEvent,
	commands as Commands,
} from "$/lib/bindings";
import { normalizeMusicSettings, validVideo, youtubeWatchUrl } from "$/app/music";
import { linkCommandTable } from "$/lib/linkCommandTable";
import { namespacedKey } from "$/lib/storageNamespace";
import type { RemoteConnectionState, RemoteSessionInfo, RemoteStoryEvent, TaskTransport } from "./transport";

export type CommandName = keyof typeof linkCommandTable;
export type BrowserPairStatus = "pending_host_approval" | "approved" | "rejected" | "expired";

export interface BrowserPairStartResult {
	requestId: string;
	pollSecret: string;
	status: BrowserPairStatus;
	expiresAtMs: number;
}

export interface BrowserPairPollResult {
	requestId: string;
	status: BrowserPairStatus;
	expiresAtMs: number;
	csrfToken?: string;
}

export interface ParsedBrowserHashPair {
	pairingId: string;
	code: string;
}

export const DEFAULT_RECONNECT_DELAYS_MS: readonly number[] = [1000, 2000, 5000, 10000];
const CSRF_STORAGE_KEY = "sandcastle.link.csrf";
const REMOTE_COMMANDS_MARKER = Symbol("sandcastle.remoteCommands");

const FALLBACK_PROMPT_FORMATS: PromptFormatsV1 = {
	memoryExtract: "Return only one JSON object.",
	memoryCompress: "Return only one JSON object {title:string,summary:string}.",
};

/** Checks whether a commands object is backed by a remote Mode B transport. */
export function isRemoteCommands(target: unknown): boolean {
	return Boolean(target && (typeof target === "object" || typeof target === "function") && (target as Record<symbol, unknown>)[REMOTE_COMMANDS_MARKER] === true);
}

/**
 * Maps positional arguments of a generated bindings command onto its named wire
 * object, dropping any trailing Tauri InvokeOptions argument.
 */
export function buildNamedArgs(argNames: readonly string[], callArgs: readonly unknown[]): Record<string, unknown> {
	const named: Record<string, unknown> = {};
	for (let i = 0; i < argNames.length; i++) {
		if (i < callArgs.length && callArgs[i] !== undefined) {
			named[argNames[i]] = callArgs[i];
		}
	}
	return named;
}

export function isIpcError(error: unknown): error is IpcErrorV1 {
	return (
		typeof error === "object" &&
		error !== null &&
		"code" in error &&
		typeof (error as { code: unknown }).code === "string" &&
		"message" in error &&
		typeof (error as { message: unknown }).message === "string"
	);
}

export function makeIpcError(code: string, message: string, retryable = false): IpcErrorV1 {
	return { code, message, retryable };
}

export function makeAmbiguousError(message = "Remote request outcome is unknown after network interruption"): IpcErrorV1 {
	return makeIpcError("LINK_AMBIGUOUS", message, false);
}

function normalizeRemoteError(error: unknown): IpcErrorV1 {
	if (isIpcError(error)) return error;
	if (typeof error === "string") {
		try {
			const parsed = JSON.parse(error) as unknown;
			if (isIpcError(parsed)) return parsed;
		} catch {
			// Plain string error.
		}
		return makeAmbiguousError(error);
	}
	if (error instanceof Error) {
		return makeAmbiguousError(error.message);
	}
	return makeAmbiguousError(String(error));
}

function isTerminalDisconnectError(error: unknown): boolean {
	const code = isIpcError(error) ? error.code : typeof error === "string" ? error : "";
	return (
		code === "LINK_HTTP_401" ||
		code === "LINK_UNAUTHORIZED" ||
		code === "LINK_FORBIDDEN" ||
		code === "LINK_HOST_NOT_FOUND" ||
		code === "LINK_TOKEN_MISSING" ||
		code === "LINK_LOCAL_NETWORK_DENIED"
	);
}

function createEmitter<T>() {
	const listeners = new Set<(event: T) => void>();
	return {
		emit(event: T) {
			for (const cb of [...listeners]) cb(event);
		},
		listen(cb: (event: T) => void): () => void {
			listeners.add(cb);
			return () => {
				listeners.delete(cb);
			};
		},
		clear() {
			listeners.clear();
		},
	};
}

function createCommandProxy(invoke: (name: CommandName, args: unknown[]) => Promise<unknown>): typeof Commands {
	const cache = new Map<string, (...args: unknown[]) => Promise<unknown>>();
	return new Proxy(
		{} as typeof Commands,
		{
			get(_target, prop) {
				if (prop === REMOTE_COMMANDS_MARKER) return true;
				if (typeof prop !== "string") return undefined;
				if (!(prop in linkCommandTable)) return undefined;
				let fn = cache.get(prop);
				if (!fn) {
					const name = prop as CommandName;
					fn = (...args: unknown[]) => invoke(name, args);
					cache.set(prop, fn);
				}
				return fn;
			},
			has(_target, prop) {
				return prop === REMOTE_COMMANDS_MARKER || (typeof prop === "string" && prop in linkCommandTable);
			},
			ownKeys() {
				return Object.keys(linkCommandTable);
			},
			getOwnPropertyDescriptor(_target, prop) {
				if (typeof prop === "string" && prop in linkCommandTable) {
					return { configurable: true, enumerable: true, writable: false };
				}
				return undefined;
			},
		},
	);
}

// ---------------------------------------------------------------------------
// App-to-App Remote Proxy Transport (Tauri client -> Rust LinkProxy -> Host)
// ---------------------------------------------------------------------------

export type TauriEventListen = <T>(
	event: string,
	handler: (event: { event: string; id: number; payload: T }) => void,
) => Promise<() => void>;

export interface RemoteProxyCallbacks {
	remoteInfo: RemoteSessionInfo;
	/** Returned by `deviceLinkConnectRemoteV1`; only this connection's events are heard. */
	connectionId: string;
	listenEvent?: TauriEventListen;
	onAmbiguousRpc?: (command: string, error: IpcErrorV1) => void;
	onConnectionState?: (state: RemoteConnectionState) => void;
	onReconnect?: () => void;
	reconnectDelaysMs?: readonly number[];
}

/** Every native remote stream emits under its own connection-scoped event names. */
export function remoteEventName(connectionId: string, kind: "task-event" | "story-event" | "archive-progress" | "disconnected"): string {
	return `link://remote/${connectionId}/${kind}`;
}

export function createRemoteProxyTransport(
	hostId: string,
	localTransport: TaskTransport,
	callbacks: RemoteProxyCallbacks,
): TaskTransport {
	const listenEvent: TauriEventListen =
		callbacks.listenEvent ?? ((event, handler) => listen(event, handler));
	const delays = callbacks.reconnectDelaysMs ?? DEFAULT_RECONNECT_DELAYS_MS;
	const stateEmitter = createEmitter<RemoteConnectionState>();
	const taskEmitter = createEmitter<{ event: string; id: number; payload: TaskEvent }>();
	const storyEmitter = createEmitter<{ payload: RemoteStoryEvent }>();
	const progressEmitter = createEmitter<{ event: string; id: number; payload: ArchiveProgressV1 }>();

	let disposed = false;
	let connectionState: RemoteConnectionState = "connected";
	let reconnectAttempt = 0;
	let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
	let connection = callbacks.connectionId;
	let unbind: (() => void)[] = [];

	function setConnectionState(next: RemoteConnectionState) {
		if (connectionState === next) return;
		connectionState = next;
		callbacks.onConnectionState?.(next);
		stateEmitter.emit(next);
	}

	function bind(id: string) {
		for (const off of unbind) off();
		unbind = [];
		connection = id;
		const live = () => !disposed && connection === id;
		const on = <T>(kind: Parameters<typeof remoteEventName>[1], handler: (event: { event: string; id: number; payload: T }) => void) => {
			void listenEvent<T>(remoteEventName(id, kind), event => {
				if (live()) handler(event);
			}).then(off => {
				if (live()) unbind.push(off);
				else off();
			});
		};
		on<TaskEvent>("task-event", event => taskEmitter.emit(event));
		on<RemoteStoryEvent>("story-event", event => storyEmitter.emit(event));
		on<ArchiveProgressV1>("archive-progress", event => progressEmitter.emit(event));
		on<unknown>("disconnected", () => scheduleReconnect());
	}

	function scheduleReconnect() {
		if (disposed || reconnectTimer !== undefined) return;
		setConnectionState("reconnecting");
		const delay = delays[Math.min(reconnectAttempt, delays.length - 1)] ?? 1000;
		reconnectAttempt++;
		reconnectTimer = setTimeout(() => {
			reconnectTimer = undefined;
			if (disposed) return;
			void localTransport.commands
				.deviceLinkEnsureLocalNetworkPermissionV1()
				.then(({ granted }) => {
					if (!granted) throw makeIpcError("LINK_LOCAL_NETWORK_DENIED", "Local network access was not allowed");
					return localTransport.commands.deviceLinkConnectRemoteV1(hostId);
				})
				.then(next => {
					if (disposed) return;
					bind(next);
					reconnectAttempt = 0;
					setConnectionState("connected");
					callbacks.onReconnect?.();
				})
				.catch(error => {
					if (disposed) return;
					if (isTerminalDisconnectError(error)) {
						setConnectionState("disconnected");
						return;
					}
					scheduleReconnect();
				});
		}, delay);
	}

	bind(connection);

	const commandsProxy = createCommandProxy(async (name, callArgs) => {
		const entry = linkCommandTable[name];
		if (entry.policy === "local_on_client") {
			const localFn = localTransport.commands[name] as (...args: unknown[]) => Promise<unknown>;
			return localFn(...callArgs);
		}
		const named = buildNamedArgs(entry.args, callArgs);
		// STRICT NO-RETRY: invoke deviceLinkRpcCallV1 exactly once.
		try {
			return await localTransport.commands.deviceLinkRpcCallV1(hostId, entry.cmd, JSON.stringify(named));
		} catch (error) {
			const normalized = normalizeRemoteError(error);
			if (normalized.code === "LINK_AMBIGUOUS") {
				callbacks.onAmbiguousRpc?.(entry.cmd, normalized);
			}
			throw normalized;
		}
	});

	return {
		remote: true,
		remoteInfo: callbacks.remoteInfo,
		commands: commandsProxy,
		window: localTransport.window,
		events: {
			musicYtState: localTransport.events.musicYtState,
			taskEvent: {
				listen: async cb => taskEmitter.listen(cb),
			},
			archiveProgressV1: {
				listen: async cb => progressEmitter.listen(cb),
			},
			storyEvent: {
				listen: async cb => storyEmitter.listen(cb),
			},
			connectionState: {
				listen: async cb => {
					cb(connectionState);
					return stateEmitter.listen(cb);
				},
			},
		},
		dispose() {
			if (disposed) return;
			disposed = true;
			clearTimeout(reconnectTimer);
			reconnectTimer = undefined;
			for (const off of unbind) off();
			unbind = [];
			taskEmitter.clear();
			storyEmitter.clear();
			progressEmitter.clear();
			stateEmitter.clear();
			void localTransport.commands.deviceLinkDisconnectRemoteV1().catch(() => {});
		},
	};
}

// ---------------------------------------------------------------------------
// Browser Pairing Bootstrap & CSRF Helpers
// ---------------------------------------------------------------------------

export function isBrowserLinkDocument(doc: Document = document): boolean {
	return doc.querySelector('meta[name="sandcastle-link"][content="v1"]') !== null;
}

export function parseBrowserPairingHash(hash: string): ParsedBrowserHashPair | null {
	const raw = hash.startsWith("#") ? hash.slice(1) : hash;
	if (!raw.startsWith("p=")) return null;
	const value = raw.slice(2);
	const dot = value.indexOf(".");
	if (dot <= 0 || dot >= value.length - 1) return null;
	const pairingId = value.slice(0, dot).trim();
	const code = value.slice(dot + 1).trim();
	if (!pairingId || !code) return null;
	return { pairingId, code };
}

/**
 * Parses `#p=<pairingId>.<code>` from location.hash and IMMEDIATELY removes it
 * via history.replaceState so the one-time bootstrap code never stays in the URL.
 */
export function consumeBrowserPairingHash(win: Pick<Window, "location" | "history"> = window): ParsedBrowserHashPair | null {
	const parsed = parseBrowserPairingHash(win.location.hash);
	if (!parsed) return null;
	win.history.replaceState(null, "", win.location.pathname + win.location.search);
	return parsed;
}

export function readStoredBrowserCsrf(): string | null {
	try {
		return sessionStorage.getItem(CSRF_STORAGE_KEY) || null;
	} catch {
		return null;
	}
}

export function writeStoredBrowserCsrf(token: string | null): void {
	try {
		if (token) sessionStorage.setItem(CSRF_STORAGE_KEY, token);
		else sessionStorage.removeItem(CSRF_STORAGE_KEY);
	} catch {
		// Private browsing or disabled storage; memory copy still works.
	}
}

async function parseErrorResponse(response: Response, fallbackCode: string): Promise<IpcErrorV1> {
	try {
		const data = (await response.json()) as unknown;
		if (isIpcError(data)) return data;
		if (typeof data === "object" && data !== null && "code" in data && typeof (data as { code: unknown }).code === "string") {
			const body = data as { code: string; message?: unknown };
			return makeIpcError(body.code, typeof body.message === "string" ? body.message : body.code, false);
		}
	} catch {
		// Non-JSON error response.
	}
	return makeIpcError(fallbackCode, `HTTP ${response.status}`, false);
}

export async function submitBrowserPair(
	input: { pairingId?: string; code: string; clientName?: string },
	fetchImpl: typeof fetch = fetch,
): Promise<BrowserPairStartResult> {
	const response = await fetchImpl("/link/v1/browser/pair", {
		method: "POST",
		credentials: "same-origin",
		headers: { "Content-Type": "application/json" },
		body: JSON.stringify({
			...(input.pairingId?.trim() ? { pairingId: input.pairingId.trim() } : {}),
			code: input.code.trim(),
			...(input.clientName?.trim() ? { clientName: input.clientName.trim() } : {}),
		}),
	});
	if (!response.ok) {
		throw await parseErrorResponse(response, response.status === 403 ? "LINK_FORBIDDEN" : "LINK_PAIRING_EXPIRED");
	}
	return (await response.json()) as BrowserPairStartResult;
}

export async function pollBrowserPair(
	requestId: string,
	pollSecret: string,
	fetchImpl: typeof fetch = fetch,
	signal?: AbortSignal,
): Promise<BrowserPairPollResult> {
	const response = await fetchImpl("/link/v1/browser/poll", {
		method: "POST",
		credentials: "same-origin",
		signal,
		headers: { "Content-Type": "application/json" },
		body: JSON.stringify({ requestId, pollSecret }),
	});
	if (!response.ok) {
		throw await parseErrorResponse(response, response.status === 401 ? "LINK_UNAUTHORIZED" : "LINK_PAIRING_EXPIRED");
	}
	return (await response.json()) as BrowserPairPollResult;
}

/**
 * Ends this browser on the host: the host forgets it and clears the cookie, so a reload asks again.
 * Rejects unless the host confirmed it, so a session still alive there is never shown as ended.
 */
export async function logoutBrowser(csrf: string | null = readStoredBrowserCsrf(), fetchImpl: typeof fetch = fetch): Promise<void> {
	if (!csrf) throw makeIpcError("LINK_UNAUTHORIZED", "Missing CSRF token", false);
	let response: Response;
	try {
		response = await fetchImpl("/link/v1/browser/logout", { method: "POST", credentials: "same-origin", headers: { "x-sandcastle-link": csrf } });
	} catch {
		throw makeIpcError("LINK_UNREACHABLE", "Logout did not reach the host", true);
	}
	if (response.status !== 200 && response.status !== 204) {
		throw await parseErrorResponse(response, response.status === 401 ? "LINK_UNAUTHORIZED" : "LINK_FORBIDDEN");
	}
}

export async function fetchBrowserCsrf(fetchImpl: typeof fetch = fetch): Promise<string> {
	const response = await fetchImpl("/link/v1/browser/csrf", {
		method: "GET",
		credentials: "same-origin",
	});
	if (!response.ok) {
		throw await parseErrorResponse(response, response.status === 401 ? "LINK_UNAUTHORIZED" : "LINK_FORBIDDEN");
	}
	const data = (await response.json()) as { csrfToken?: unknown };
	if (typeof data.csrfToken !== "string" || !data.csrfToken) {
		throw makeIpcError("LINK_UNAUTHORIZED", "Missing CSRF token", false);
	}
	writeStoredBrowserCsrf(data.csrfToken);
	return data.csrfToken;
}

export async function fetchBrowserBootstrap(fetchImpl: typeof fetch = fetch): Promise<RemoteSessionInfo> {
	const response = await fetchImpl("/link/v1/bootstrap", {
		method: "GET",
		credentials: "same-origin",
	});
	if (!response.ok) {
		throw await parseErrorResponse(response, response.status === 401 ? "LINK_UNAUTHORIZED" : "LINK_FORBIDDEN");
	}
	const raw = (await response.json()) as {
		storyDatabaseId: string;
		hostDeviceId: string;
		hostName: string;
		role: LinkRoleV1;
		peerKind: LinkPeerKindV1;
		restoreGeneration: number | string;
		visibilityEpoch: number | string;
		viewPort: number;
	};
	return {
		mode: "browser",
		storyDatabaseId: raw.storyDatabaseId,
		hostDeviceId: raw.hostDeviceId,
		hostName: raw.hostName,
		role: raw.role,
		peerKind: raw.peerKind,
		restoreGeneration: String(raw.restoreGeneration),
		visibilityEpoch: String(raw.visibilityEpoch),
		viewPort: raw.viewPort,
	};
}

// ---------------------------------------------------------------------------
// Mobile/PC Browser Remote HTTP + fetch() SSE Transport
// ---------------------------------------------------------------------------

export interface RemoteHttpTransportOptions {
	remoteInfo: RemoteSessionInfo;
	csrfToken?: string | null;
	fetchImpl?: typeof fetch;
	onAmbiguousRpc?: (command: string, error: IpcErrorV1) => void;
	onConnectionState?: (state: RemoteConnectionState) => void;
	onReconnect?: () => void;
	onUnauthorized?: () => void;
	reconnectDelaysMs?: readonly number[];
	/** Auto-start SSE stream immediately (default true). */
	autoConnectStream?: boolean;
}

export interface SseFrame {
	event: string;
	data: string;
}

export function parseSseBuffer(buffer: string): { frames: SseFrame[]; remainder: string } {
	const normalized = buffer.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
	const parts = normalized.split("\n\n");
	const remainder = parts.pop() ?? "";
	const frames: SseFrame[] = [];
	for (const chunk of parts) {
		if (!chunk.trim()) continue;
		let event = "message";
		const dataLines: string[] = [];
		for (const line of chunk.split("\n")) {
			if (!line || line.startsWith(":")) continue;
			if (line.startsWith("event:")) {
				event = line.slice(6).trim();
			} else if (line.startsWith("data:")) {
				const value = line.slice(5);
				dataLines.push(value.startsWith(" ") ? value.slice(1) : value);
			}
		}
		if (dataLines.length > 0) {
			frames.push({ event, data: dataLines.join("\n") });
		}
	}
	return { frames, remainder };
}

const BROWSER_MUSIC_KEY = "sandcastle.musicSettings";

/** A browser never embeds YouTube, so it never holds that consent. */
const browserMusicOf = (raw: unknown): MusicSettings => ({ ...normalizeMusicSettings(raw), allowYoutubeEmbed: false });
function readBrowserMusic(): MusicSettings {
	try {
		return browserMusicOf(JSON.parse(localStorage.getItem(namespacedKey(BROWSER_MUSIC_KEY)) ?? "null"));
	} catch {
		return browserMusicOf(null);
	}
}

/**
 * A browser has no music of its own on the host: nothing of it is sent there. Settings stay in
 * this browser, and YouTube only opens as a checked outside link.
 */
async function browserMusic(name: string, callArgs: unknown[]): Promise<unknown> {
	if (name === "musicLibraryGetV1") return { version: 1, folders: [], tracks: [], playlists: [], localDefaultOverrides: {}, localCueOverrides: {} };
	if (name === "musicSettingsGetV1") return readBrowserMusic();
	if (name === "musicSettingsSetV1") {
		const next = browserMusicOf({ ...readBrowserMusic(), ...(callArgs[0] as object | undefined) });
		try {
			localStorage.setItem(namespacedKey(BROWSER_MUSIC_KEY), JSON.stringify(next));
		} catch {
			throw makeIpcError("MUSIC_SETTINGS_UNSAVED", "This browser could not keep the music settings");
		}
		return next;
	}
	if (name === "musicOpenYoutubeExternalV1") {
		const [videoId, startSeconds] = callArgs as [unknown, unknown];
		if (typeof videoId !== "string" || !(startSeconds === null || startSeconds === undefined || typeof startSeconds === "number") || !validVideo(videoId, startSeconds ?? null)) {
			throw makeIpcError("VALIDATION_ERROR", "Not a YouTube video");
		}
		window.open(youtubeWatchUrl(videoId, startSeconds ?? null), "_blank", "noopener,noreferrer");
		return null;
	}
	throw makeIpcError("MUSIC_LOCAL_UNAVAILABLE_IN_BROWSER", "Music of this device is not available in a browser");
}

export function createRemoteHttpTransport(options: RemoteHttpTransportOptions): TaskTransport {
	const fetchImpl = options.fetchImpl ?? fetch;
	const delays = options.reconnectDelaysMs ?? DEFAULT_RECONNECT_DELAYS_MS;

	const taskEmitter = createEmitter<{ event: string; id: number; payload: TaskEvent }>();
	const storyEmitter = createEmitter<{ payload: RemoteStoryEvent }>();
	const progressEmitter = createEmitter<{ event: string; id: number; payload: ArchiveProgressV1 }>();
	const stateEmitter = createEmitter<RemoteConnectionState>();

	let csrfToken: string | null = options.csrfToken ?? readStoredBrowserCsrf();
	let csrfInFlight: Promise<string> | null = null;
	let disposed = false;
	let streamStarted = false;
	let hasConnectedOnce = false;
	let reconnectAttempt = 0;
	let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
	let streamAbort: AbortController | null = null;
	let connectionState: RemoteConnectionState = "connected";
	let eventSeq = 0;
	let frontendErrorCount = 0;
	let frontendErrorWindowStart = Date.now();

	if (csrfToken) writeStoredBrowserCsrf(csrfToken);

	function setConnectionState(next: RemoteConnectionState) {
		if (connectionState === next) return;
		connectionState = next;
		options.onConnectionState?.(next);
		stateEmitter.emit(next);
	}

	async function ensureCsrf(forceRefresh = false): Promise<string> {
		if (!forceRefresh && csrfToken) return csrfToken;
		if (csrfInFlight) return csrfInFlight;
		csrfInFlight = fetchBrowserCsrf(fetchImpl)
			.then(token => {
				csrfToken = token;
				return token;
			})
			.finally(() => {
				csrfInFlight = null;
			});
		return csrfInFlight;
	}

	function dispatchSseFrame(frame: SseFrame): boolean {
		if (frame.event === "heartbeat") return true;
		let parsed: unknown;
		try {
			parsed = JSON.parse(frame.data);
		} catch {
			return false;
		}
		if (frame.event === "task_event") {
			taskEmitter.emit({ event: "task://event", id: ++eventSeq, payload: parsed as TaskEvent });
			return true;
		}
		if (frame.event === "story_changed" || frame.event === "visibility_changed" || frame.event === "restore_changed") {
			storyEmitter.emit({ payload: parsed as RemoteStoryEvent });
			return true;
		}
		if (frame.event === "archive_progress") {
			progressEmitter.emit({ event: "archive://progress", id: ++eventSeq, payload: parsed as ArchiveProgressV1 });
			return true;
		}
		return false;
	}

	function scheduleStreamReconnect() {
		if (disposed || reconnectTimer !== undefined) return;
		setConnectionState("reconnecting");
		const delay = delays[Math.min(reconnectAttempt, delays.length - 1)] ?? 1000;
		reconnectAttempt++;
		reconnectTimer = setTimeout(() => {
			reconnectTimer = undefined;
			if (!disposed) void connectStream();
		}, delay);
	}

	async function connectStream(): Promise<void> {
		if (disposed) return;
		streamAbort?.abort();
		const controller = new AbortController();
		streamAbort = controller;

		let token: string;
		try {
			token = await ensureCsrf();
		} catch (error) {
			if (disposed) return;
			if (isIpcError(error) && error.code === "LINK_UNAUTHORIZED") {
				setConnectionState("disconnected");
				options.onUnauthorized?.();
				return;
			}
			scheduleStreamReconnect();
			return;
		}
		if (disposed) return;

		let response: Response;
		try {
			// Use POST + fetch() streaming (never EventSource) so browsers always attach
			// Origin + Sec-Fetch-Site: same-origin + X-Sandcastle-Link CSRF header.
			response = await fetchImpl("/link/v1/events", {
				method: "POST",
				credentials: "same-origin",
				headers: {
					"X-Sandcastle-Link": token,
					Accept: "text/event-stream",
				},
				signal: controller.signal,
			});
		} catch {
			if (disposed || controller.signal.aborted) return;
			scheduleStreamReconnect();
			return;
		}

		if (disposed) return;

		if (response.status === 401) {
			writeStoredBrowserCsrf(null);
			csrfToken = null;
			setConnectionState("disconnected");
			options.onUnauthorized?.();
			return;
		}
		if (response.status === 403) {
			// Session CSRF may have rotated after reconnect; refresh once before backoff.
			try {
				await ensureCsrf(true);
			} catch (error) {
				if (isIpcError(error) && error.code === "LINK_UNAUTHORIZED") {
					setConnectionState("disconnected");
					options.onUnauthorized?.();
					return;
				}
			}
			scheduleStreamReconnect();
			return;
		}
		if (!response.ok || !response.body) {
			scheduleStreamReconnect();
			return;
		}

		const reconnected = hasConnectedOnce;
		hasConnectedOnce = true;
		reconnectAttempt = 0;
		setConnectionState("connected");
		if (reconnected) {
			options.onReconnect?.();
		}

		const reader = response.body.getReader();
		const decoder = new TextDecoder("utf-8");
		let buffer = "";
		try {
			while (!disposed) {
				const { done, value } = await reader.read();
				if (done) break;
				if (value) {
					buffer += decoder.decode(value, { stream: true });
					const { frames, remainder } = parseSseBuffer(buffer);
					buffer = remainder;
					for (const frame of frames) {
						dispatchSseFrame(frame);
					}
				}
			}
		} catch {
			// Stream aborted or network dropped; fall through to reconnect unless disposed.
		} finally {
			reader.releaseLock();
		}

		if (!disposed && !controller.signal.aborted) {
			scheduleStreamReconnect();
		}
	}

	function startStream() {
		if (streamStarted || disposed) return;
		streamStarted = true;
		void connectStream();
	}

	if (options.autoConnectStream !== false) {
		startStream();
	}

	const commandsProxy = createCommandProxy(async (name, callArgs) => {
		const entry = linkCommandTable[name];
		// Browser-mode LocalOnClient handling:
		// - htmlViewV1 goes to host RPC (registers on isolated :viewPort)
		// - diagHeartbeatV1 is a local no-op
		// - diagReportFrontendErrorV1 is rate-limited local console logging (no RPC)
		// - promptFormatsV1 returns standard format strings locally
		if (entry.policy === "local_on_client" && name !== "htmlViewV1") {
			if (name === "fileSaveWrittenV1") throw makeIpcError("FILE_SAVE_UNSUPPORTED", "Native save requires the Windows app");
			if (name.startsWith("music")) return browserMusic(name, callArgs);
			if (name === "diagHeartbeatV1") return undefined;
			if (name === "diagReportFrontendErrorV1") {
				const now = Date.now();
				if (now - frontendErrorWindowStart > 60_000) {
					frontendErrorWindowStart = now;
					frontendErrorCount = 0;
				}
				if (frontendErrorCount < 10) {
					frontendErrorCount++;
					console.warn("[Sandcastle remote error]", callArgs[0]);
				}
				return undefined;
			}
			if (name === "promptFormatsV1") {
				return structuredClone(FALLBACK_PROMPT_FORMATS);
			}
		}

		let token: string;
		try {
			token = await ensureCsrf();
		} catch (error) {
			if (isIpcError(error) && error.code === "LINK_UNAUTHORIZED") {
				options.onUnauthorized?.();
			}
			throw error;
		}

		const named = buildNamedArgs(entry.args, callArgs);
		let response: Response;
		// STRICT NO-RETRY: POST /link/v1/rpc/{cmd} is sent at most ONCE.
		// Any transport drop after send throws LINK_AMBIGUOUS and never resends.
		try {
			response = await fetchImpl(`/link/v1/rpc/${entry.cmd}`, {
				method: "POST",
				credentials: "same-origin",
				headers: {
					"Content-Type": "application/json",
					"X-Sandcastle-Link": token,
				},
				body: JSON.stringify(named),
			});
		} catch (error) {
			const ambiguous = makeAmbiguousError(error instanceof Error ? error.message : String(error));
			options.onAmbiguousRpc?.(entry.cmd, ambiguous);
			throw ambiguous;
		}

		if (response.ok) {
			try {
				return await response.json();
			} catch (error) {
				const ambiguous = makeAmbiguousError(error instanceof Error ? error.message : "Failed to decode RPC response");
				options.onAmbiguousRpc?.(entry.cmd, ambiguous);
				throw ambiguous;
			}
		}

		const fallbackCode =
			response.status === 401
				? "LINK_UNAUTHORIZED"
				: response.status === 403
					? "LINK_FORBIDDEN"
					: response.status === 408
						? "LINK_AMBIGUOUS"
						: "LINK_AMBIGUOUS";
		const err = await parseErrorResponse(response, fallbackCode);
		if (response.status === 401) {
			writeStoredBrowserCsrf(null);
			csrfToken = null;
			setConnectionState("disconnected");
			options.onUnauthorized?.();
		} else if (err.code === "LINK_AMBIGUOUS") {
			options.onAmbiguousRpc?.(entry.cmd, err);
		}
		throw err;
	});

	return {
		remote: true,
		remoteInfo: options.remoteInfo,
		commands: commandsProxy,
		events: {
			taskEvent: {
				listen: async cb => {
					startStream();
					return taskEmitter.listen(cb);
				},
			},
			archiveProgressV1: {
				listen: async cb => {
					startStream();
					return progressEmitter.listen(cb);
				},
			},
			storyEvent: {
				listen: async cb => {
					startStream();
					return storyEmitter.listen(cb);
				},
			},
			connectionState: {
				listen: async cb => {
					cb(connectionState);
					return stateEmitter.listen(cb);
				},
			},
		},
		dispose() {
			if (disposed) return;
			disposed = true;
			clearTimeout(reconnectTimer);
			reconnectTimer = undefined;
			streamAbort?.abort();
			streamAbort = null;
			taskEmitter.clear();
			storyEmitter.clear();
			progressEmitter.clear();
			stateEmitter.clear();
		},
	};
}
