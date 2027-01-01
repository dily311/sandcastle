import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { applyAppearance, restoreForCurrentNamespace } from "$/app/appearance.svelte";
import { saveWritten } from "$/app/files";
import { createAppLinkController, createBrowserLinkController } from "$/app/link.svelte";
import { createUnsent, draftKey } from "$/app/unsent.svelte";
import { linkCommandTable } from "$/lib/linkCommandTable";
import {
	buildNamedArgs,
	consumeBrowserPairingHash,
	createRemoteHttpTransport,
	createRemoteProxyTransport,
	fetchBrowserBootstrap,
	fetchBrowserCsrf,
	isBrowserLinkDocument,
	isRemoteCommands,
	parseBrowserPairingHash,
	parseSseBuffer,
	readStoredBrowserCsrf,
	remoteEventName,
	writeStoredBrowserCsrf,
	type TauriEventListen,
} from "$/lib/ipc/remoteTransport";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { RemoteConnectionState, RemoteSessionInfo, TaskTransport } from "$/lib/ipc/transport";
import {
	getStorageNamespace,
	namespacedKey,
	setStorageNamespace,
	storageNamespaceForRemote,
} from "$/lib/storageNamespace";
import { keepPlace, placeOf } from "$/pages/story/places";

function makeRemoteInfo(overrides: Partial<RemoteSessionInfo> = {}): RemoteSessionInfo {
	return {
		mode: "app",
		hostId: "host-1",
		storyDatabaseId: "story-db-remote-999",
		hostDeviceId: "dev-host-1",
		hostName: "Living Room PC",
		role: "chat",
		peerKind: "app",
		restoreGeneration: "4",
		visibilityEpoch: "12",
		viewPort: 37913,
		...overrides,
	};
}

function makeSseResponse(chunks: string[], status = 200): Response {
	const encoder = new TextEncoder();
	const stream = new ReadableStream<Uint8Array>({
		start(controller) {
			for (const chunk of chunks) {
				controller.enqueue(encoder.encode(chunk));
			}
			controller.close();
		},
	});
	return new Response(stream, {
		status,
		headers: { "Content-Type": "text/event-stream" },
	});
}

function createFakeEventBus() {
	const handlers = new Map<string, Set<(ev: { event: string; id: number; payload: unknown }) => void>>();
	const listenEvent: TauriEventListen = async (event, handler) => {
		let set = handlers.get(event);
		if (!set) {
			set = new Set();
			handlers.set(event, set);
		}
		const wrapped = handler as (ev: { event: string; id: number; payload: unknown }) => void;
		set.add(wrapped);
		return () => {
			set?.delete(wrapped);
		};
	};
	function emit(event: string, payload: unknown) {
		for (const cb of handlers.get(event) ?? []) {
			cb({ event, id: 1, payload });
		}
	}
	return { listenEvent, emit };
}

beforeEach(() => {
	localStorage.clear();
	sessionStorage.clear();
	setStorageNamespace("");
});

afterEach(() => {
	vi.useRealTimers();
	vi.restoreAllMocks();
	setStorageNamespace("");
	delete window.SandcastleFiles;
});

describe("linkCommandTable proxy & argument mapping", () => {
	it("maps positional args to named JSON fields and drops trailing InvokeOptions", () => {
		const named = buildNamedArgs(
			linkCommandTable.storyTimelineV1.args,
			["story-1", "scene", ["p-1"], 50, { headers: { extra: "ignored" } }],
		);
		expect(named).toEqual({
			storyId: "story-1",
			channel: "scene",
			viewerIds: ["p-1"],
			limit: 50,
		});
		expect(buildNamedArgs(linkCommandTable.healthV1.args, [{ headers: {} }])).toEqual({});
	});

	it("exposes every command from linkCommandTable on the remote proxy", () => {
		const local = createMockTransport();
		const bus = createFakeEventBus();
		const remote = createRemoteProxyTransport("host-1", local, {
			remoteInfo: makeRemoteInfo(),
			connectionId: "conn-1",
			listenEvent: bus.listenEvent,
		});
		expect(isRemoteCommands(remote.commands)).toBe(true);
		expect(isRemoteCommands(local.commands)).toBe(false);

		const tableKeys = Object.keys(linkCommandTable);
		expect(tableKeys.length).toBeGreaterThan(180);
		for (const key of tableKeys) {
			expect(typeof remote.commands[key as keyof typeof linkCommandTable]).toBe("function");
		}
		remote.dispose?.();
	});
});

describe("createRemoteProxyTransport (App-to-App Mode B)", () => {
	it("routes local_on_client commands locally and forwards remote commands via deviceLinkRpcCallV1", async () => {
		const local = createMockTransport();
		const bus = createFakeEventBus();

		const htmlSpy = vi.spyOn(local.commands, "htmlViewV1").mockResolvedValue("sc-view://local-1");
		const hbSpy = vi.spyOn(local.commands, "diagHeartbeatV1").mockResolvedValue(undefined);
		const errSpy = vi.spyOn(local.commands, "diagReportFrontendErrorV1").mockResolvedValue(undefined);
		const fmtSpy = vi.spyOn(local.commands, "promptFormatsV1").mockResolvedValue({ memoryExtract: "A", memoryCompress: "B" });
		const rpcSpy = vi.spyOn(local.commands, "deviceLinkRpcCallV1").mockResolvedValue([{ id: "s-1" }]);

		const mockWindow = {
			framed: async () => true,
			maximized: async () => false,
			minimize: async () => {},
			toggleMaximize: async () => {},
			close: async () => {},
			onResized: async () => () => {},
		};
		const localWithWindow: TaskTransport = { ...local, window: mockWindow };

		const remote = createRemoteProxyTransport("host-1", localWithWindow, {
			remoteInfo: makeRemoteInfo(),
			connectionId: "conn-1",
			listenEvent: bus.listenEvent,
		});

		expect(remote.window).toBe(mockWindow);
		expect(remote.remote).toBe(true);

		// LocalOnClient commands stay local
		expect(await remote.commands.htmlViewV1("<p>hi</p>")).toBe("sc-view://local-1");
		await remote.commands.diagHeartbeatV1(true);
		await remote.commands.diagReportFrontendErrorV1({ kind: "test", message: "boom", stack: null });
		expect(await remote.commands.promptFormatsV1()).toEqual({ memoryExtract: "A", memoryCompress: "B" });

		expect(htmlSpy).toHaveBeenCalledWith("<p>hi</p>");
		expect(hbSpy).toHaveBeenCalledWith(true);
		expect(errSpy).toHaveBeenCalledTimes(1);
		expect(fmtSpy).toHaveBeenCalledTimes(1);
		expect(rpcSpy).not.toHaveBeenCalled();

		// Remote command forwards via deviceLinkRpcCallV1 with camelCase named args
		const result = await remote.commands.storyTimelineV1("story-1", null, ["v1"], 25);
		expect(result).toEqual([{ id: "s-1" }]);
		expect(rpcSpy).toHaveBeenCalledTimes(1);
		expect(rpcSpy).toHaveBeenCalledWith(
			"host-1",
			"story_timeline_v1",
			JSON.stringify({ storyId: "story-1", channel: null, viewerIds: ["v1"], limit: 25 }),
		);

		remote.dispose?.();
	});

	it("STRICT NO-RETRY: throws LINK_AMBIGUOUS, calls deviceLinkRpcCallV1 exactly once, and triggers onAmbiguousRpc", async () => {
		const local = createMockTransport();
		const bus = createFakeEventBus();
		const ambiguous = { code: "LINK_AMBIGUOUS", message: "dropped after send", retryable: false };
		const rpcSpy = vi.spyOn(local.commands, "deviceLinkRpcCallV1").mockRejectedValue(ambiguous);
		const onAmbiguousRpc = vi.fn();

		const remote = createRemoteProxyTransport("host-1", local, {
			remoteInfo: makeRemoteInfo(),
			connectionId: "conn-1",
			listenEvent: bus.listenEvent,
			onAmbiguousRpc,
		});

		await expect(
			remote.commands.generateStartV1({
				storyId: "s-1",
				channel: "scene",
				profileId: "p-1",
				requestId: "req-1",
				speakerIds: ["c-1"],
				audienceIds: ["u-1", "c-1"],
				groupSecretFilter: false,
			}),
		).rejects.toMatchObject({ code: "LINK_AMBIGUOUS" });

		expect(rpcSpy).toHaveBeenCalledTimes(1);
		expect(onAmbiguousRpc).toHaveBeenCalledTimes(1);
		expect(onAmbiguousRpc).toHaveBeenCalledWith("generate_start_v1", ambiguous);
		remote.dispose?.();
	});

	it("forwards only this connection's events and reconnects with exponential backoff when it ends", async () => {
		vi.useFakeTimers();
		const local = createMockTransport();
		const bus = createFakeEventBus();
		const connectSpy = vi
			.spyOn(local.commands, "deviceLinkConnectRemoteV1")
			.mockRejectedValueOnce({ code: "LINK_UNREACHABLE", message: "offline", retryable: true })
			.mockResolvedValueOnce("conn-2");
		const disconnectSpy = vi.spyOn(local.commands, "deviceLinkDisconnectRemoteV1").mockResolvedValue(null);

		const states: RemoteConnectionState[] = [];
		const onReconnect = vi.fn();
		const remote = createRemoteProxyTransport("host-1", local, {
			remoteInfo: makeRemoteInfo(),
			connectionId: "conn-1",
			listenEvent: bus.listenEvent,
			onConnectionState: s => states.push(s),
			onReconnect,
			reconnectDelaysMs: [1000, 2000],
		});
		await vi.advanceTimersByTimeAsync(0);

		const receivedTasks: unknown[] = [];
		const receivedStories: unknown[] = [];
		await remote.events.taskEvent.listen(ev => receivedTasks.push(ev.payload));
		await remote.events.storyEvent?.listen(ev => receivedStories.push(ev.payload));

		bus.emit(remoteEventName("conn-1", "task-event"), { kind: "lifecycleChanged", databaseId: "tdb", revision: "2", taskId: "t1", attemptId: null, status: "running", version: "1" });
		bus.emit(remoteEventName("conn-1", "story-event"), { kind: "storyChanged", visibilityEpoch: "13", restoreGeneration: "4" });
		// The host this device also runs emits its own changes under the plain name. They are not the remote host's.
		bus.emit("link://story-event", { kind: "storyChanged", visibilityEpoch: "99", restoreGeneration: "99" });
		bus.emit("link://task-event", { kind: "lifecycleChanged", databaseId: "local", revision: "9", taskId: "x", attemptId: null, status: "running", version: "1" });

		expect(receivedTasks).toHaveLength(1);
		expect(receivedStories).toEqual([{ kind: "storyChanged", visibilityEpoch: "13", restoreGeneration: "4" }]);

		bus.emit(remoteEventName("conn-1", "disconnected"), null);
		expect(states).toEqual(["reconnecting"]);

		await vi.advanceTimersByTimeAsync(1000);
		expect(connectSpy).toHaveBeenCalledTimes(1);
		expect(onReconnect).not.toHaveBeenCalled();

		await vi.advanceTimersByTimeAsync(2000);
		expect(connectSpy).toHaveBeenCalledTimes(2);
		expect(states).toEqual(["reconnecting", "connected"]);
		expect(onReconnect).toHaveBeenCalledTimes(1);

		// A late event of the closed connection is dropped; the new one is heard.
		bus.emit(remoteEventName("conn-1", "story-event"), { kind: "restoreChanged", visibilityEpoch: "1", restoreGeneration: "1" });
		bus.emit(remoteEventName("conn-1", "disconnected"), null);
		expect(states).toEqual(["reconnecting", "connected"]);
		bus.emit(remoteEventName("conn-2", "story-event"), { kind: "storyChanged", visibilityEpoch: "14", restoreGeneration: "4" });
		expect(receivedStories).toEqual([
			{ kind: "storyChanged", visibilityEpoch: "13", restoreGeneration: "4" },
			{ kind: "storyChanged", visibilityEpoch: "14", restoreGeneration: "4" },
		]);

		remote.dispose?.();
		bus.emit(remoteEventName("conn-2", "story-event"), { kind: "storyChanged", visibilityEpoch: "15", restoreGeneration: "4" });
		expect(receivedStories).toHaveLength(2);
		expect(disconnectSpy).toHaveBeenCalledTimes(1);
	});
});

describe("createRemoteHttpTransport & browser pairing helpers (Browser Mode B)", () => {
	it("parses #p= pairing fragment and immediately strips it via history.replaceState", () => {
		expect(parseBrowserPairingHash("#p=pair-123.code-abc")).toEqual({
			pairingId: "pair-123",
			code: "code-abc",
		});
		expect(parseBrowserPairingHash("#/settings/link")).toBeNull();
		expect(parseBrowserPairingHash("#p=missingdot")).toBeNull();

		const replaceState = vi.fn();
		const fakeWin = {
			location: { hash: "#p=pair-99.secret-xyz", pathname: "/", search: "?x=1" } as Location,
			history: { replaceState } as unknown as History,
		};
		expect(consumeBrowserPairingHash(fakeWin)).toEqual({
			pairingId: "pair-99",
			code: "secret-xyz",
		});
		expect(replaceState).toHaveBeenCalledTimes(1);
		expect(replaceState).toHaveBeenCalledWith(null, "", "/?x=1");
	});

	it("detects <meta name=\"sandcastle-link\" content=\"v1\"> explicitly", () => {
		expect(isBrowserLinkDocument(document)).toBe(false);
		const meta = document.createElement("meta");
		meta.name = "sandcastle-link";
		meta.content = "v1";
		document.head.appendChild(meta);
		try {
			expect(isBrowserLinkDocument(document)).toBe(true);
		} finally {
			meta.remove();
		}
	});

	it("refreshes CSRF token via /link/v1/browser/csrf, sends X-Sandcastle-Link on RPC, and routes htmlViewV1 to host", async () => {
		const calls: { url: string; init?: RequestInit }[] = [];
		const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
			const url = String(input);
			calls.push({ url, init });
			if (url === "/link/v1/browser/csrf") {
				return new Response(JSON.stringify({ csrfToken: "csrf-fresh-1" }), { status: 200 });
			}
			if (url === "/link/v1/bootstrap") {
				return new Response(
					JSON.stringify({
						storyDatabaseId: "story-db-browser-7",
						hostDeviceId: "host-dev-1",
						hostName: "Office PC",
						role: "chat",
						peerKind: "browser",
						restoreGeneration: 5,
						visibilityEpoch: 22,
						viewPort: 37913,
					}),
					{ status: 200 },
				);
			}
			if (url === "/link/v1/rpc/html_view_v1") {
				return new Response(JSON.stringify("https://192.168.0.10:37913/view-abc"), { status: 200 });
			}
			if (url === "/link/v1/rpc/story_list_v1") {
				return new Response(JSON.stringify([]), { status: 200 });
			}
			return new Response("not found", { status: 404 });
		}) as unknown as typeof fetch;

		const bootstrap = await fetchBrowserBootstrap(fetchImpl);
		expect(bootstrap.storyDatabaseId).toBe("story-db-browser-7");
		expect(bootstrap.restoreGeneration).toBe("5");
		expect(bootstrap.visibilityEpoch).toBe("22");

		// Simulate reload with no CSRF in memory or sessionStorage -> refreshes via GET /link/v1/browser/csrf
		writeStoredBrowserCsrf(null);
		const transport = createRemoteHttpTransport({
			remoteInfo: bootstrap,
			fetchImpl,
			autoConnectStream: false,
		});

		const list = await transport.commands.storyListV1(false);
		expect(list).toEqual([]);
		expect(readStoredBrowserCsrf()).toBe("csrf-fresh-1");

		// Verify CSRF header & credentials
		const rpcCall = calls.find(c => c.url === "/link/v1/rpc/story_list_v1")!;
		expect(rpcCall.init?.method).toBe("POST");
		expect(rpcCall.init?.credentials).toBe("same-origin");
		expect(rpcCall.init?.headers).toEqual({
			"Content-Type": "application/json",
			"X-Sandcastle-Link": "csrf-fresh-1",
		});
		expect(rpcCall.init?.body).toBe(JSON.stringify({ includeDeleted: false }));

		// Browser htmlViewV1 MUST go to host RPC (registers on :viewPort)
		const viewUrl = await transport.commands.htmlViewV1("<div>panel</div>");
		expect(viewUrl).toBe("https://192.168.0.10:37913/view-abc");

		// Local-only browser commands do NOT hit network
		const callsBeforeLocal = calls.length;
		await transport.commands.diagHeartbeatV1(true);
		const formats = await transport.commands.promptFormatsV1();
		expect(formats.memoryExtract).toBeTruthy();
		expect(calls.length).toBe(callsBeforeLocal);

		transport.dispose?.();
	});

	it("STRICT NO-RETRY: network drop after RPC send throws LINK_AMBIGUOUS and calls fetch EXACTLY ONCE", async () => {
		const fetchImpl = vi.fn(async (input: RequestInfo | URL) => {
			if (String(input).startsWith("/link/v1/rpc/")) {
				throw new TypeError("Failed to fetch");
			}
			return new Response(JSON.stringify({ csrfToken: "csrf-tok" }), { status: 200 });
		}) as unknown as typeof fetch;

		const onAmbiguousRpc = vi.fn();
		const transport = createRemoteHttpTransport({
			remoteInfo: makeRemoteInfo({ mode: "browser", peerKind: "browser" }),
			csrfToken: "csrf-tok",
			fetchImpl,
			onAmbiguousRpc,
			autoConnectStream: false,
		});

		await expect(
			transport.commands.sendUserMessageV1({
				storyId: "s-1",
				channel: "scene",
				kind: "user",
				actorId: "u-1",
				audienceIds: ["u-1"],
				body: "Hello!",
				literalDraft: false,
				expectedVisibilityEpoch: "12",
				expectedRestoreGeneration: "4",
			}),
		).rejects.toMatchObject({ code: "LINK_AMBIGUOUS" });

		// Fetch MUST be called exactly once — never replayed!
		expect(fetchImpl).toHaveBeenCalledTimes(1);
		expect(onAmbiguousRpc).toHaveBeenCalledTimes(1);
		expect(onAmbiguousRpc.mock.calls[0][0]).toBe("send_user_message_v1");

		transport.dispose?.();
	});

	it("streams SSE via fetch() POST with CSRF header, parses frames, and reconnects on drop", async () => {
		vi.useFakeTimers();
		let streamCount = 0;
		const eventRequests: RequestInit[] = [];
		const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
			const url = String(input);
			if (url === "/link/v1/events") {
				streamCount++;
				eventRequests.push(init ?? {});
				if (streamCount === 1) {
					return makeSseResponse([
						"event: heartbeat\ndata: {}\n\n",
						'event: story_changed\ndata: {"kind":"storyChanged","visibilityEpoch":"15","restoreGeneration":"4"}\n\n',
						'event: task_event\ndata: {"kind":"lifecycleChanged","databaseId":"tdb","revision":"9","taskId":"t1","attemptId":null,"status":"completed","version":"2"}\n\n',
					]);
				}
				// Second connection stays open until aborted
				return new Response(
					new ReadableStream<Uint8Array>({
						start() {
							// Keep open
						},
					}),
					{ status: 200, headers: { "Content-Type": "text/event-stream" } },
				);
			}
			return new Response(JSON.stringify({ csrfToken: "csrf-sse" }), { status: 200 });
		}) as unknown as typeof fetch;

		const onReconnect = vi.fn();
		const states: RemoteConnectionState[] = [];
		const transport = createRemoteHttpTransport({
			remoteInfo: makeRemoteInfo({ mode: "browser", peerKind: "browser" }),
			csrfToken: "csrf-sse",
			fetchImpl,
			onReconnect,
			onConnectionState: s => states.push(s),
			reconnectDelaysMs: [1000, 2000],
			autoConnectStream: false,
		});

		const stories: unknown[] = [];
		const tasks: unknown[] = [];
		await transport.events.storyEvent?.listen(ev => stories.push(ev.payload));
		await transport.events.taskEvent.listen(ev => tasks.push(ev.payload));

		// Flush initial stream consumption
		await vi.advanceTimersByTimeAsync(10);
		expect(stories).toEqual([{ kind: "storyChanged", visibilityEpoch: "15", restoreGeneration: "4" }]);
		expect(tasks).toHaveLength(1);
		expect(eventRequests[0].method).toBe("POST");
		expect(eventRequests[0].credentials).toBe("same-origin");
		expect((eventRequests[0].headers as Record<string, string>)["X-Sandcastle-Link"]).toBe("csrf-sse");

		// First stream closed -> reconnecting -> after 1000ms reconnects & fires onReconnect
		expect(states).toContain("reconnecting");
		await vi.advanceTimersByTimeAsync(1000);
		expect(streamCount).toBe(2);
		expect(onReconnect).toHaveBeenCalledTimes(1);
		expect(states.at(-1)).toBe("connected");

		transport.dispose?.();
	});

	it("parses multi-chunk SSE frames cleanly with CRLF normalization", () => {
		const step1 = parseSseBuffer("event: story_changed\r\ndata: {\"kind\":\"story");
		expect(step1.frames).toEqual([]);
		const step2 = parseSseBuffer(step1.remainder + "Changed\"}\r\n\r\nevent: heartbeat\r\ndata: {}\r\n\r\n");
		expect(step2.frames).toEqual([
			{ event: "story_changed", data: '{"kind":"storyChanged"}' },
			{ event: "heartbeat", data: "{}" },
		]);
		expect(step2.remainder).toBe("");
	});

	it("fetchBrowserCsrf throws LINK_UNAUTHORIZED on 401", async () => {
		const fetchImpl = vi.fn(async () => new Response("", { status: 401 })) as unknown as typeof fetch;
		await expect(fetchBrowserCsrf(fetchImpl)).rejects.toMatchObject({ code: "LINK_UNAUTHORIZED" });
	});
});

describe("Storage namespace isolation & remote file export guard", () => {
	it("isolates unsent drafts, places, appearance, and LAST_STORY under remote:<storyDatabaseId>: even when remote unsent.prune() runs", () => {
		// 1. Seed local data in default namespace ("")
		setStorageNamespace("");
		const localUnsent = createUnsent();
		const localDraftKey = draftKey({
			storyId: "local-story-1",
			channel: "scene",
			personaId: "p-local",
			audience: [],
			restoreGeneration: "1",
		});
		localUnsent.set(localDraftKey, "My precious local draft");
		keepPlace("local-story-1", "42");
		localStorage.setItem(namespacedKey("sandcastle.lastStory"), "local-story-1");
		applyAppearance({
			theme: "butter",
			themePicture: true,
			colorMode: "light",
			language: "ko",
			messages: "theme",
			speech: "plain",
			names: "plain",
		});

		// 2. Switch to remote namespace using bootstrap.storyDatabaseId
		setStorageNamespace(storageNamespaceForRemote("remote-story-db-abc"));
		expect(getStorageNamespace()).toBe("remote:remote-story-db-abc:");

		const remoteUnsent = createUnsent();
		const remoteDraftKey = draftKey({
			storyId: "remote-story-9",
			channel: "scene",
			personaId: "p-remote",
			audience: [],
			restoreGeneration: "7",
		});
		remoteUnsent.set(remoteDraftKey, "Remote draft");
		// Prune remote unsent against ONLY remote stories — must NEVER touch local drafts!
		remoteUnsent.prune(["remote-story-9"], "7");
		keepPlace("remote-story-9", "100");
		localStorage.setItem(namespacedKey("sandcastle.lastStory"), "remote-story-9");
		applyAppearance({
			theme: "white",
			themePicture: false,
			colorMode: "dark",
			language: "en",
			messages: "plain",
			speech: "plain",
			names: "plain",
		});

		expect(placeOf("remote-story-9")).toBe("100");
		expect(placeOf("local-story-1")).toBeNull();
		expect(localStorage.getItem("remote:remote-story-db-abc:sandcastle.unsent")).toContain("Remote draft");

		// 3. Switch back to local namespace — everything local is 100% intact!
		setStorageNamespace("");
		void restoreForCurrentNamespace();
		const restoredLocalUnsent = createUnsent();
		expect(restoredLocalUnsent.get(localDraftKey)).toBe("My precious local draft");
		expect(restoredLocalUnsent.get(remoteDraftKey)).toBe("");
		expect(placeOf("local-story-1")).toBe("42");
		expect(placeOf("remote-story-9")).toBeNull();
		expect(localStorage.getItem("sandcastle.lastStory")).toBe("local-story-1");
		expect(JSON.parse(localStorage.getItem("sandcastle.appearance") ?? "{}")).toMatchObject({
			theme: "butter",
			colorMode: "light",
			language: "ko",
		});
	});

	it("saveWritten bypasses Android SandcastleFiles.saveFrom in remote mode and reads chunks via fileReadV1", async () => {
		const saveFrom = vi.fn();
		const save = vi.fn();
		window.SandcastleFiles = { save, saveFrom };

		const local = createMockTransport();
		const bus = createFakeEventBus();
		const rpcSpy = vi.spyOn(local.commands, "deviceLinkRpcCallV1").mockResolvedValueOnce({
			dataBase64: btoa("hello-remote"),
			nextOffset: null,
		});

		const remote = createRemoteProxyTransport("host-1", local, {
			remoteInfo: makeRemoteInfo(),
			connectionId: "conn-1",
			listenEvent: bus.listenEvent,
		});

		await saveWritten(remote.commands, "opaque-file-id-1", "export.charx", "application/zip");
		expect(saveFrom).not.toHaveBeenCalled();
		expect(rpcSpy).toHaveBeenCalledWith("host-1", "file_read_v1", JSON.stringify({ path: "opaque-file-id-1", offset: "0" }));
		expect(save).toHaveBeenCalledTimes(1);
		expect(save.mock.calls[0][0]).toBe("export.charx");

		remote.dispose?.();
	});

	it("createAppLinkController unmounts current App, switches namespace to remote:<storyDatabaseId>:, and remounts cleanly", async () => {
		const local = createMockTransport();
		const bus = createFakeEventBus();
		vi.spyOn(local.commands, "deviceLinkBootstrapHostV1").mockResolvedValue({
			storyDatabaseId: "db-story-xyz",
			hostDeviceId: "host-dev-xyz",
			hostName: "Desk PC",
			role: "manage",
			peerKind: "app",
			restoreGeneration: "3",
			visibilityEpoch: "9",
			viewPort: 37913,
		});
		vi.spyOn(local.commands, "deviceLinkConnectRemoteV1").mockResolvedValue("conn-app-1");
		vi.spyOn(local.commands, "deviceLinkDisconnectRemoteV1").mockResolvedValue(null);

		const events: string[] = [];
		let mountedTransport: TaskTransport | null = local;

		const ctrl = createAppLinkController(local, {
			listenEvent: bus.listenEvent,
			unmountCurrent: () => {
				events.push(`unmount:${getStorageNamespace()}`);
				mountedTransport = null;
			},
			mountApp: transport => {
				events.push(`mount:${getStorageNamespace()}:${transport.remote ? "remote" : "local"}`);
				mountedTransport = transport;
			},
		});

		await ctrl.connectAppHost("host-42");
		expect(events).toEqual([
			"unmount:",
			"mount:remote:db-story-xyz::remote",
		]);
		expect(getStorageNamespace()).toBe("remote:db-story-xyz:");
		expect(mountedTransport?.remote).toBe(true);
		expect(mountedTransport?.remoteInfo?.storyDatabaseId).toBe("db-story-xyz");

		await ctrl.disconnectRemote();
		expect(events).toEqual([
			"unmount:",
			"mount:remote:db-story-xyz::remote",
			"unmount:remote:db-story-xyz:",
			"mount::local",
		]);
		expect(getStorageNamespace()).toBe("");
		expect(mountedTransport).toBe(local);
	});
});

describe("browser logout (P1-3)", () => {
	it("disconnecting a browser session posts the CSRF-checked logout, forgets the CSRF token, and returns to the gate", async () => {
		writeStoredBrowserCsrf("csrf-live");
		const fetchSpy = vi.fn(async () => new Response(null, { status: 204 }));
		vi.stubGlobal("fetch", fetchSpy);
		const mounted: string[] = [];
		const ctrl = createBrowserLinkController({
			mountApp: () => mounted.push("app"),
			mountGate: reason => mounted.push(`gate:${reason}`),
			unmountCurrent: () => {},
		});
		await ctrl.controller.disconnectRemote();
		expect(fetchSpy).toHaveBeenCalledWith("/link/v1/browser/logout", expect.objectContaining({ method: "POST", credentials: "same-origin", headers: { "x-sandcastle-link": "csrf-live" } }));
		expect(readStoredBrowserCsrf()).toBeNull();
		expect(mounted).toEqual(["gate:disconnected"]);
		vi.unstubAllGlobals();
	});

	it("uses the CSRF token of the session it entered and never pretends a failed logout succeeded", async () => {
		const outcomes: (() => Promise<Response>)[] = [
			async () => new Response(JSON.stringify({ code: "LINK_FORBIDDEN", message: "csrf", retryable: false }), { status: 403 }),
			async () => new Response("oops", { status: 500 }),
			async () => {
				throw new TypeError("network down");
			},
		];
		for (const outcome of outcomes) {
			const fetchImpl = vi.fn(outcome);
			const mounted: string[] = [];
			const ctrl = createBrowserLinkController({ mountApp: () => mounted.push("app"), mountGate: reason => mounted.push(`gate:${reason}`), unmountCurrent: () => {}, fetchImpl });
			await ctrl.enterRemoteSession(makeRemoteInfo({ mode: "browser", peerKind: "browser" }), "csrf-memory");
			writeStoredBrowserCsrf(null);
			await expect(ctrl.controller.disconnectRemote()).rejects.toMatchObject({ code: expect.any(String) });
			expect(fetchImpl).toHaveBeenCalledWith("/link/v1/browser/logout", expect.objectContaining({ headers: { "x-sandcastle-link": "csrf-memory" } }));
			expect(mounted).toEqual(["app"]);
		}
		const mounted: string[] = [];
		const fetchImpl = vi.fn(async () => new Response(null, { status: 204 }));
		const ctrl = createBrowserLinkController({ mountApp: () => mounted.push("app"), mountGate: reason => mounted.push(`gate:${reason}`), unmountCurrent: () => {}, fetchImpl });
		writeStoredBrowserCsrf(null);
		await expect(ctrl.controller.disconnectRemote()).rejects.toMatchObject({ code: "LINK_UNAUTHORIZED" });
		expect(fetchImpl).not.toHaveBeenCalled();
		expect(mounted).toEqual([]);
	});
});

describe("Browser Mode B music stays in the browser (0 RPC)", () => {
	const VIDEO = "dQw4w9WgXcQ";
	const args: Record<string, unknown[]> = {
		musicLibraryGetV1: [],
		musicSettingsGetV1: [],
		musicSettingsSetV1: [{ volume: 30 }],
		musicPickFolderV1: [true],
		musicPickFilesV1: [],
		musicBgmPickFilesV1: [],
		musicBgmAdoptV1: [[], []],
		musicBgmPlaylistUpsertV1: [null, "bgm", []],
		musicFolderRemoveV1: ["f-1"],
		musicFolderRescanV1: ["f-1"],
		musicFolderScanCancelV1: ["f-1"],
		musicTrackAddLocalV1: ["C:\\Music\\a.mp3"],
		musicTrackAddYoutubeV1: [`https://youtu.be/${VIDEO}`, null],
		musicTrackUpdateV1: ["t-1", "a", "", "", []],
		musicTagsReadV1: [],
		musicTrackArtV1: ["t-1", false],
		musicTrackArtSetV1: ["t-1", null],
		musicTrackRemoveV1: ["t-1"],
		musicPlaylistUpsertV1: [null, "list", []],
		musicPlaylistRemoveV1: ["p-1"],
		musicCueOverrideSetV1: ["db", "s", "rain", null],
		musicDefaultOverrideSetV1: ["db", "s", null],
		musicPruneMissingV1: [],
		musicStreamTokenV1: ["t-1"],
		musicStreamTokenCheckV1: ["tok"],
		musicStreamTokenRevokeV1: ["tok"],
		musicYtBridgeUrlV1: [],
		musicYtOpenV1: [{ videoId: VIDEO, startSeconds: null, autoplay: true, volume: 50, muted: false, loopTrack: false, playGen: 1, bounds: { x: 0, y: 0, width: 256, height: 200 } }],
		musicYtControlV1: [{ action: { kind: "play" }, playGen: 1 }],
		musicYtCloseV1: [null],
		musicOpenYoutubeExternalV1: [VIDEO, 30],
	};
	const answered = new Set(["musicLibraryGetV1", "musicSettingsGetV1", "musicSettingsSetV1", "musicOpenYoutubeExternalV1"]);

	beforeEach(() => {
		localStorage.clear();
		setStorageNamespace(storageNamespaceForRemote("db-browser-music"));
		writeStoredBrowserCsrf(null);
	});
	afterEach(() => {
		setStorageNamespace("");
		vi.restoreAllMocks();
	});

	function browser() {
		const fetchImpl = vi.fn(async () => new Response("{}", { status: 200 })) as unknown as typeof fetch;
		const transport = createRemoteHttpTransport({ remoteInfo: makeRemoteInfo({ mode: "browser", peerKind: "browser" }), fetchImpl, autoConnectStream: false });
		return { fetchImpl, transport };
	}

	it("covers every one of the 31 local music commands", () => {
		const local = Object.entries(linkCommandTable).filter(([name, e]) => name.startsWith("music") && e.policy === "local_on_client").map(([name]) => name);
		expect(local).toHaveLength(31);
		expect(local.sort()).toEqual(Object.keys(args).sort());
	});

	it.each(Object.keys(args))("%s never sends an HTTP request to the host", async name => {
		const { fetchImpl, transport } = browser();
		const open = vi.spyOn(window, "open").mockReturnValue(null);
		const call = (transport.commands as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>)[name](...args[name]);
		if (answered.has(name)) await expect(call).resolves.toBeDefined();
		else await expect(call).rejects.toMatchObject({ code: "MUSIC_LOCAL_UNAVAILABLE_IN_BROWSER" });
		expect(fetchImpl).not.toHaveBeenCalled();
		if (name === "musicOpenYoutubeExternalV1") expect(open).toHaveBeenCalledWith(`https://www.youtube.com/watch?v=${VIDEO}&t=30s`, "_blank", "noopener,noreferrer");
		transport.dispose?.();
	});

	it("shows an empty library and keeps music settings in this browser, without the YouTube consent", async () => {
		const { fetchImpl, transport } = browser();
		expect(await transport.commands.musicLibraryGetV1()).toEqual({ version: 1, folders: [], tracks: [], playlists: [], localDefaultOverrides: {}, localCueOverrides: {} });
		expect(await transport.commands.musicSettingsGetV1()).toMatchObject({ volume: 60, allowYoutubeEmbed: false, fadeMs: 800 });
		const saved = await transport.commands.musicSettingsSetV1({ volume: 250, muted: true, allowYoutubeEmbed: true, onLeaveStory: "keep" });
		expect(saved).toMatchObject({ volume: 100, muted: true, allowYoutubeEmbed: false, onLeaveStory: "keep" });
		expect(JSON.parse(localStorage.getItem(namespacedKey("sandcastle.musicSettings"))!)).toEqual(saved);
		expect(localStorage.getItem("sandcastle.musicSettings")).toBeNull();
		transport.dispose?.();
		const again = browser();
		expect(await again.transport.commands.musicSettingsGetV1()).toEqual(saved);
		expect(fetchImpl).not.toHaveBeenCalled();
		expect(again.fetchImpl).not.toHaveBeenCalled();
		again.transport.dispose?.();
	});

	it("opens only checked YouTube ids outside", async () => {
		const { fetchImpl, transport } = browser();
		const open = vi.spyOn(window, "open").mockReturnValue(null);
		for (const [id, start] of [["short", null], [VIDEO, 86401], ["javascript:x", null]] as const) {
			await expect(transport.commands.musicOpenYoutubeExternalV1(id, start)).rejects.toMatchObject({ code: "VALIDATION_ERROR" });
		}
		expect(open).not.toHaveBeenCalled();
		expect(fetchImpl).not.toHaveBeenCalled();
		transport.dispose?.();
	});
});
