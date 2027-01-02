import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "$/app/App.svelte";
import { registerRemoteController } from "$/app/link.svelte";
import type { LinkStatusV1_Serialize as LinkStatus } from "$/lib/bindings";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { RemoteConnectionState, RemoteSessionInfo, RemoteStoryEvent, TaskTransport } from "$/lib/ipc/transport";
import { setStorageNamespace } from "$/lib/storageNamespace";
import { toasts } from "$/ui/notices.svelte";
import BrowserLinkGate from "./BrowserLinkGate.svelte";
import { setNarrow } from "../../../vitest.setup";

function makeRemoteTransport(overrides: Partial<RemoteSessionInfo> = {}) {
	const base = createMockTransport();
	const stateListeners = new Set<(state: RemoteConnectionState) => void>();
	const storyListeners = new Set<(ev: { payload: RemoteStoryEvent }) => void>();
	let currentState: RemoteConnectionState = "connected";

	const remoteInfo: RemoteSessionInfo = {
		mode: "app",
		hostId: "host-pc-1",
		storyDatabaseId: "story-db-remote-1",
		hostDeviceId: "dev-host-1",
		hostName: "거실 PC",
		role: "chat",
		peerKind: "app",
		restoreGeneration: "2",
		visibilityEpoch: "5",
		viewPort: 37913,
		...overrides,
	};

	const transport: TaskTransport = {
		...base,
		remote: true,
		remoteInfo,
		events: {
			...base.events,
			storyEvent: {
				listen: async cb => {
					storyListeners.add(cb);
					return () => storyListeners.delete(cb);
				},
			},
			connectionState: {
				listen: async cb => {
					cb(currentState);
					stateListeners.add(cb);
					return () => stateListeners.delete(cb);
				},
			},
		},
		dispose: vi.fn(),
	};

	return {
		transport,
		emitState(next: RemoteConnectionState) {
			currentState = next;
			for (const cb of stateListeners) cb(next);
		},
		emitStoryEvent(payload: RemoteStoryEvent) {
			for (const cb of storyListeners) cb({ payload });
		},
	};
}

beforeEach(() => {
	history.replaceState(null, "", "#/");
	localStorage.clear();
	sessionStorage.clear();
	setStorageNamespace("");
	setNarrow(false);
});

afterEach(() => {
	vi.useRealTimers();
	vi.restoreAllMocks();
	registerRemoteController(null);
	cleanup();
	toasts.length = 0;
});

describe("Mode B UI: RemoteBanner, BrowserLinkGate, and DeviceLinkSection Connect & Chat", () => {
	it("shows always-visible RemoteBanner in App remote mode, updates on reconnecting, syncs on story_changed, and calls disconnect", async () => {
		const { transport, emitState, emitStoryEvent } = makeRemoteTransport();
		const listSpy = vi.spyOn(transport.commands, "storyListV1");
		const diagSpy = vi.spyOn(transport.commands, "diagTailV1");
		const onDisconnect = vi.fn();

		render(App, { transport, onDisconnect });
		const banner = await screen.findByRole("region", { name: "원격 연결 상태" });
		expect(within(banner).getByRole("status")).toHaveTextContent("거실 PC에 연결됨 · 데이터 저장 안 함");
		expect(within(banner).getByText("대화 전용")).toBeInTheDocument();

		// diagTailV1 is host_only and must NOT be called in remote mode
		expect(diagSpy).not.toHaveBeenCalled();

		// SSE reconnecting updates banner text
		emitState("reconnecting");
		await waitFor(() =>
			expect(within(banner).getByRole("status")).toHaveTextContent("거실 PC에 재연결 중…"),
		);

		// SSE story_changed triggers live story list resync
		const callsBeforeEvent = listSpy.mock.calls.length;
		emitStoryEvent({ kind: "storyChanged", visibilityEpoch: "5", restoreGeneration: "2" });
		await waitFor(() => expect(listSpy.mock.calls.length).toBeGreaterThan(callsBeforeEvent));

		// Clicking [로컬로 돌아가기] invokes onDisconnect
		await fireEvent.click(within(banner).getByRole("button", { name: "로컬로 돌아가기" }));
		expect(onDisconnect).toHaveBeenCalledTimes(1);
	});

	it("shows browser-mode disconnect label on RemoteBanner and remote session summary in Settings -> Device Link", async () => {
		history.replaceState(null, "", "#/settings/link");
		const { transport } = makeRemoteTransport({
			mode: "browser",
			peerKind: "browser",
			hostName: "Studio PC",
			role: "chat",
		});
		const statusSpy = vi.spyOn(transport.commands, "deviceLinkStatusV1");
		const disconnectRemote = vi.fn().mockResolvedValue(undefined);
		registerRemoteController({
			connectAppHost: vi.fn(),
			disconnectRemote,
		});

		render(App, { transport });
		const banner = await screen.findByRole("region", { name: "원격 연결 상태" });
		expect(within(banner).getByRole("status")).toHaveTextContent("Studio PC에 연결됨 · 데이터 저장 안 함");
		expect(within(banner).getByRole("button", { name: "연결 끊기" })).toBeInTheDocument();

		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		expect(await main.findByText("원격 세션에 연결되어 있습니다")).toBeInTheDocument();
		expect(statusSpy).not.toHaveBeenCalled();

		await fireEvent.click(within(banner).getByRole("button", { name: "연결 끊기" }));
		expect(disconnectRemote).toHaveBeenCalledTimes(1);
	});

	it("DeviceLinkSection renders [바로 대화하기] on saved hosts, disables it for transfer_only, and connects on click", async () => {
		history.replaceState(null, "", "#/settings/link");
		const transport = createMockTransport();
		const status: LinkStatus = {
			running: false,
			hostName: "My Phone",
			interfaces: ["192.168.0.15"],
			lastBindAddrs: [],
			fixedPort: 37912,
			fixedViewPort: 37913,
			defaultRole: "chat",
			spkiSha256: null,
			peers: [],
			pendingBrowser: null,
			hosts: [
				{
					hostId: "host-chat",
					hostName: "Home PC",
					addresses: ["192.168.0.10"],
					port: 37912,
					spkiSha256Hex: "a".repeat(64),
					role: "chat",
					pairedAtMs: String(Date.now()),
					lastConnectedMs: String(Date.now()),
				},
				{
					hostId: "host-transfer",
					hostName: "Archive PC",
					addresses: ["192.168.0.20"],
					port: 37912,
					spkiSha256Hex: "b".repeat(64),
					role: "transfer_only",
					pairedAtMs: String(Date.now()),
					lastConnectedMs: String(Date.now()),
				},
			],
		};
		vi.spyOn(transport.commands, "deviceLinkStatusV1").mockResolvedValue(status);
		const connectAppHost = vi.fn().mockResolvedValue(undefined);
		registerRemoteController({
			connectAppHost,
			disconnectRemote: vi.fn(),
		});

		render(App, { transport });
		await screen.findByRole("navigation", { name: "화면" });
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		await main.findByRole("heading", { name: "기기 연결", level: 2 });

		const connectButtons = await main.findAllByRole("button", { name: "바로 대화하기" });
		expect(connectButtons).toHaveLength(2);
		expect(connectButtons[0]).not.toBeDisabled();
		expect(connectButtons[1]).toBeDisabled();

		await fireEvent.click(connectButtons[0]);
		await waitFor(() => expect(connectAppHost).toHaveBeenCalledWith("host-chat"));
	});

	it("BrowserLinkGate auto-submits #p= pair, waits for PC approval, polls until approved, and calls onAuthenticated", async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true });
		let pollCount = 0;
		const fetchImpl = vi.fn(async (input: RequestInfo | URL) => {
			const url = String(input);
			if (url === "/link/v1/browser/pair") {
				return new Response(
					JSON.stringify({
						requestId: "req-b-1",
						pollSecret: "secret-poll-1",
						status: "pending_host_approval",
						expiresAtMs: Date.now() + 120_000,
					}),
					{ status: 200 },
				);
			}
			if (url === "/link/v1/browser/poll") {
				pollCount++;
				if (pollCount === 1) {
					return new Response(
						JSON.stringify({
							requestId: "req-b-1",
							status: "pending_host_approval",
							expiresAtMs: Date.now() + 118_000,
						}),
						{ status: 200 },
					);
				}
				return new Response(
					JSON.stringify({
						requestId: "req-b-1",
						status: "approved",
						expiresAtMs: Date.now() + 116_000,
						csrfToken: "csrf-browser-approved",
					}),
					{ status: 200 },
				);
			}
			if (url === "/link/v1/bootstrap") {
				return new Response(
					JSON.stringify({
						storyDatabaseId: "story-db-pc-42",
						hostDeviceId: "pc-dev-42",
						hostName: "My Desktop",
						role: "chat",
						peerKind: "browser",
						restoreGeneration: 1,
						visibilityEpoch: 3,
						viewPort: 37913,
					}),
					{ status: 200 },
				);
			}
			return new Response("", { status: 404 });
		}) as unknown as typeof fetch;

		const onAuthenticated = vi.fn();
		render(BrowserLinkGate, {
			initialHashPair: { pairingId: "pair-77", code: "boot-code-88" },
			fetchImpl,
			pollIntervalMs: 500,
			onAuthenticated,
		});

		expect(await screen.findByText("PC 호스트에서 승인 대기 중…")).toBeInTheDocument();

		await vi.advanceTimersByTimeAsync(500);
		expect(pollCount).toBe(1);
		expect(onAuthenticated).not.toHaveBeenCalled();

		await vi.advanceTimersByTimeAsync(500);
		await waitFor(() => expect(onAuthenticated).toHaveBeenCalledTimes(1));
		expect(onAuthenticated).toHaveBeenCalledWith({
			csrfToken: "csrf-browser-approved",
			bootstrap: {
				mode: "browser",
				storyDatabaseId: "story-db-pc-42",
				hostDeviceId: "pc-dev-42",
				hostName: "My Desktop",
				role: "chat",
				peerKind: "browser",
				restoreGeneration: "1",
				visibilityEpoch: "3",
				viewPort: 37913,
			},
		});
	});

	it("BrowserLinkGate pairs a camera-less PC with only the 6-digit code, and still accepts a pasted #p= link", async () => {
		const bodies: Record<string, unknown>[] = [];
		const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
			if (String(input) === "/link/v1/browser/pair") {
				bodies.push(JSON.parse(String(init?.body)) as Record<string, unknown>);
				if (bodies.length === 1) return new Response(JSON.stringify({ code: "LINK_INVALID_PAIRING_CREDENTIAL" }), { status: 401 });
				return new Response(
					JSON.stringify({ requestId: "req-1", pollSecret: "poll-1", status: "pending_host_approval", expiresAtMs: Date.now() + 60_000 }),
					{ status: 200 },
				);
			}
			return new Response(JSON.stringify({ requestId: "req-1", status: "pending_host_approval", expiresAtMs: Date.now() + 60_000 }), { status: 200 });
		}) as unknown as typeof fetch;

		render(BrowserLinkGate, { fetchImpl, pollIntervalMs: 60_000, onAuthenticated: vi.fn() });

		expect(screen.queryByLabelText("페어링 ID")).toBeNull();
		const submit = screen.getByRole("button", { name: "연결 요청" });
		const code = screen.getByLabelText("6자리 코드");
		await fireEvent.input(code, { target: { value: "12345" } });
		expect(submit).toBeDisabled();

		await fireEvent.input(code, { target: { value: "111111" } });
		await fireEvent.click(submit);
		expect(await screen.findByRole("alert")).toHaveTextContent(/코드가 맞지 않습니다/);
		expect(bodies[0]).toEqual({ code: "111111", clientName: "Web Browser" });

		await fireEvent.click(screen.getByRole("button", { name: "QR 주소 붙여넣기" }));
		await fireEvent.input(screen.getByLabelText("QR 주소(#p= 포함)"), {
			target: { value: "https://192.168.0.12:48210/#p=pair-77.boot-code-88" },
		});
		await fireEvent.click(screen.getByRole("button", { name: "연결 요청" }));
		expect(await screen.findByText("PC 호스트에서 승인 대기 중…")).toBeInTheDocument();
		expect(bodies[1]).toEqual({ pairingId: "pair-77", code: "boot-code-88", clientName: "Web Browser" });
	});

	it("BrowserLinkGate polls one request at a time, aborts it on cancel, and a stale poll error never touches a newer request (P1-15)", async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true });
		const polls: { requestId: string; reject: (error: unknown) => void; signal?: AbortSignal | null }[] = [];
		let pairs = 0;
		const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
			const url = String(input);
			if (url === "/link/v1/browser/pair") {
				pairs++;
				return new Response(JSON.stringify({ requestId: `req-${pairs}`, pollSecret: "poll", status: "pending_host_approval", expiresAtMs: Date.now() + 60_000 }), { status: 200 });
			}
			if (url === "/link/v1/browser/poll") {
				const { requestId } = JSON.parse(String(init?.body)) as { requestId: string };
				return new Promise<Response>((_, reject) => polls.push({ requestId, reject, signal: init?.signal }));
			}
			return new Response("", { status: 404 });
		}) as unknown as typeof fetch;

		render(BrowserLinkGate, { initialHashPair: { pairingId: "pair-1", code: "code-1" }, fetchImpl, pollIntervalMs: 500, onAuthenticated: vi.fn() });
		expect(await screen.findByText("PC 호스트에서 승인 대기 중…")).toBeInTheDocument();

		await vi.advanceTimersByTimeAsync(2_000);
		expect(polls).toHaveLength(1);

		await fireEvent.click(screen.getByRole("button", { name: "취소" }));
		expect(polls[0].signal?.aborted).toBe(true);

		await fireEvent.input(screen.getByLabelText("6자리 코드"), { target: { value: "123456" } });
		await fireEvent.click(screen.getByRole("button", { name: "연결 요청" }));
		expect(await screen.findByText("PC 호스트에서 승인 대기 중…")).toBeInTheDocument();

		polls[0].reject(new TypeError("network down"));
		await vi.advanceTimersByTimeAsync(0);
		expect(screen.queryByRole("alert")).toBeNull();
		expect(screen.getByText("PC 호스트에서 승인 대기 중…")).toBeInTheDocument();

		await vi.advanceTimersByTimeAsync(500);
		expect(polls).toHaveLength(2);
		expect(polls[1].requestId).toBe("req-2");
		vi.useRealTimers();
	});
	it("BrowserLinkGate cancelled while the approved session is still loading never signs in (P1-15)", async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true });
		sessionStorage.clear();
		let release: (value: Response) => void = () => {};
		const fetchImpl = vi.fn(async (input: RequestInfo | URL) => {
			const url = String(input);
			if (url === "/link/v1/browser/pair") return new Response(JSON.stringify({ requestId: "req-1", pollSecret: "poll", status: "pending_host_approval", expiresAtMs: Date.now() + 60_000 }), { status: 200 });
			if (url === "/link/v1/browser/poll") return new Response(JSON.stringify({ requestId: "req-1", status: "approved", expiresAtMs: Date.now() + 60_000, csrfToken: "csrf-late" }), { status: 200 });
			if (url === "/link/v1/bootstrap") return new Promise<Response>(resolve => (release = resolve));
			return new Response("", { status: 404 });
		}) as unknown as typeof fetch;
		const onAuthenticated = vi.fn();
		render(BrowserLinkGate, { initialHashPair: { pairingId: "pair-1", code: "code-1" }, fetchImpl, pollIntervalMs: 500, onAuthenticated });
		expect(await screen.findByText("PC 호스트에서 승인 대기 중…")).toBeInTheDocument();
		await vi.advanceTimersByTimeAsync(500);
		await waitFor(() => expect(fetchImpl).toHaveBeenCalledWith("/link/v1/bootstrap", expect.anything()));
		await fireEvent.click(screen.getByRole("button", { name: "취소" }));
		release(new Response(JSON.stringify({ storyDatabaseId: "db", hostDeviceId: "pc", hostName: "PC", role: "chat", peerKind: "browser", restoreGeneration: 1, visibilityEpoch: 1, viewPort: 37913 }), { status: 200 }));
		await vi.advanceTimersByTimeAsync(0);
		await Promise.resolve();
		expect(onAuthenticated).toHaveBeenCalledTimes(0);
		expect(sessionStorage.length).toBe(0);
		expect(screen.queryByRole("alert")).toBeNull();
		vi.useRealTimers();
	});
});
