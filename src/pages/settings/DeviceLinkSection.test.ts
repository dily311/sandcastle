import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LinkPairingV1, LinkStatusV1_Serialize as LinkStatus } from "$/lib/bindings";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import App from "../../app/App.svelte";
import { setNarrow } from "../../../vitest.setup";

function makeStatus(overrides: Partial<LinkStatus> = {}): LinkStatus {
	return {
		running: false,
		hostName: "My Desktop",
		interfaces: ["192.168.0.12", "100.80.12.34"],
		lastBindAddrs: ["192.168.0.12"],
		fixedPort: 48210,
		fixedViewPort: 48211,
		defaultRole: "chat",
		spkiSha256: null,
		peers: [],
		pendingBrowser: null,
		hosts: [],
		...overrides,
	};
}

function makePairing(overrides: Partial<LinkPairingV1> = {}): LinkPairingV1 {
	return {
		pairingId: "pair-0194-abcd",
		qrUri: "sandcastle-link://v1?hostName=My+Desktop&addresses=192.168.0.12&port=48210&spkiSha256=" + "a".repeat(64) + "&pairingId=pair-0194-abcd&appQrCode=secretcode123456&defaultRole=chat",
		browserUrls: ["https://192.168.0.12:48210/#p=pair-0194-abcd.browserboot123"],
		browserCode: "730518",
		manualSpake2Code: "482913",
		expiresAtMs: String(Date.now() + 180_000),
		...overrides,
	};
}

beforeEach(() => {
	history.replaceState(null, "", "#/settings/link");
	localStorage.clear();
	setNarrow(false);
});

afterEach(() => {
	vi.useRealTimers();
	cleanup();
	toasts.length = 0;
});

async function openDeviceLink(initialStatus: LinkStatus = makeStatus()) {
	let currentStatus = structuredClone(initialStatus);
	const transport = createMockTransport();

	const statusSpy = vi.spyOn(transport.commands, "deviceLinkStatusV1").mockImplementation(async () => structuredClone(currentStatus));
	const startSpy = vi.spyOn(transport.commands, "deviceLinkStartHostV1").mockImplementation(async input => {
		currentStatus = {
			...currentStatus,
			running: true,
			hostName: input.hostName,
			lastBindAddrs: [...input.bindAddrs],
			fixedPort: input.fixedPort,
			fixedViewPort: input.fixedViewPort,
			defaultRole: input.defaultRole,
			spkiSha256: "f".repeat(64),
		};
		return null;
	});
	const stopSpy = vi.spyOn(transport.commands, "deviceLinkStopHostV1").mockImplementation(async () => {
		currentStatus = { ...currentStatus, running: false, pendingBrowser: null };
		return null;
	});
	const createPairingSpy = vi.spyOn(transport.commands, "deviceLinkCreatePairingV1").mockImplementation(async () => makePairing());
	const cancelPairingSpy = vi.spyOn(transport.commands, "deviceLinkCancelPairingV1").mockResolvedValue(null);
	const approveBrowserSpy = vi.spyOn(transport.commands, "deviceLinkApproveBrowserV1").mockImplementation(async () => {
		currentStatus = { ...currentStatus, pendingBrowser: null };
		return null;
	});
	const rejectBrowserSpy = vi.spyOn(transport.commands, "deviceLinkRejectBrowserV1").mockImplementation(async () => {
		currentStatus = { ...currentStatus, pendingBrowser: null };
		return null;
	});
	const revokePeerSpy = vi.spyOn(transport.commands, "deviceLinkRevokePeerV1").mockImplementation(async peerId => {
		currentStatus = { ...currentStatus, peers: currentStatus.peers.filter(p => p.peerId !== peerId) };
		return null;
	});
	const pairQrSpy = vi.spyOn(transport.commands, "deviceLinkPairQrV1").mockImplementation(async (_qrUri, _clientName) => {
		const host = {
			hostId: "host-qr-1",
			hostName: "Studio PC",
			addresses: ["192.168.0.50"],
			port: 48210,
			spkiSha256Hex: "b".repeat(64),
			role: "chat" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		currentStatus = { ...currentStatus, hosts: [...currentStatus.hosts, host] };
		return host;
	});
	const pairManualSpy = vi.spyOn(transport.commands, "deviceLinkPairManualV1").mockImplementation(async input => {
		const host = {
			hostId: "host-manual-1",
			hostName: "Bedroom PC",
			addresses: [input.address],
			port: input.port,
			spkiSha256Hex: "c".repeat(64),
			role: "manage" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		currentStatus = { ...currentStatus, hosts: [...currentStatus.hosts, host] };
		return host;
	});
	const pingHostSpy = vi.spyOn(transport.commands, "deviceLinkPingHostV1").mockResolvedValue({
		hostName: "Studio PC",
		spkiSha256: "b".repeat(64),
		peerId: "peer-self",
		role: "chat",
		peerKind: "app",
	});
	const forgetHostSpy = vi.spyOn(transport.commands, "deviceLinkForgetHostV1").mockImplementation(async hostId => {
		currentStatus = { ...currentStatus, hosts: currentStatus.hosts.filter(h => h.hostId !== hostId) };
		return null;
	});

	render(App, { transport });
	await screen.findByRole("navigation", { name: "화면" });
	const main = within(await screen.findByRole("dialog", { name: "설정" }));
	await main.findByRole("heading", { name: "기기 연결", level: 2 });

	return {
		main,
		transport,
		setStatus: (next: LinkStatus) => {
			currentStatus = structuredClone(next);
		},
		spies: {
			statusSpy,
			startSpy,
			stopSpy,
			createPairingSpy,
			cancelPairingSpy,
			approveBrowserSpy,
			rejectBrowserSpy,
			revokePeerSpy,
			pairQrSpy,
			pairManualSpy,
			pingHostSpy,
			forgetHostSpy,
		},
	};
}

type Main = Awaited<ReturnType<typeof openDeviceLink>>["main"];
async function openConnect(main: Main) {
	await fireEvent.click(await main.findByRole("button", { name: "연결하기" }));
	return within(await screen.findByRole("dialog", { name: "다른 기기에 연결" }));
}
async function fromMenu(main: Main, host: string, item: string) {
	await fireEvent.click(await main.findByRole("button", { name: `${host} 메뉴` }));
	await fireEvent.click(await screen.findByRole("menuitem", { name: item }));
}

describe("DeviceLinkSection & PairDialog", () => {
	it("allows connections by itself when a device is added while they are off", async () => {
		const { main, spies } = await openDeviceLink();
		await fireEvent.click(await main.findByRole("button", { name: "기기 추가" }));
		expect(await screen.findByRole("dialog", { name: "새 기기 추가" })).toBeInTheDocument();
		expect(spies.startSpy).toHaveBeenCalledTimes(1);
		expect(spies.createPairingSpy).toHaveBeenCalledTimes(1);
	});

	it("renders host status, starts and stops host with selected config, and shows 30s firewall notice", async () => {
		vi.useFakeTimers({ shouldAdvanceTime: true });
		const { main, spies } = await openDeviceLink();

		expect(await main.findByLabelText("이 기기 이름")).toHaveValue("My Desktop");
		expect(main.getByText(/Tailscale HTTPS/)).toBeInTheDocument();

		// Select second interface too & change role to manage
		await fireEvent.click(main.getByLabelText("100.80.12.34"));
		await fireEvent.change(main.getByRole("combobox", { name: "새 기기에 허용할 범위" }), { target: { value: "manage" } });

		// Start host
		const toggle = main.getByRole("switch", { name: "연결 허용" });
		await fireEvent.click(toggle);

		await waitFor(() =>
			expect(spies.startSpy).toHaveBeenCalledWith({
				hostName: "My Desktop",
				bindAddrs: ["192.168.0.12", "100.80.12.34"],
				fixedPort: 48210,
				fixedViewPort: 48211,
				defaultRole: "manage",
			}),
		);
		expect(await main.findByText(/실행 중/)).toBeInTheDocument();

		// After 30s running with 0 peers, firewall check notice appears
		await vi.advanceTimersByTimeAsync(30_000);
		expect(await main.findByText(/Windows Defender 방화벽/)).toBeInTheDocument();

		// Stop host
		await fireEvent.click(main.getByRole("switch", { name: "연결 허용" }));
		await waitFor(() => expect(spies.stopSpy).toHaveBeenCalledTimes(1));
		expect(await main.findByText(/꺼져 있습니다/)).toBeInTheDocument();
	});

	it("opens PairDialog with App QR, Browser QR/URL, Manual SPAKE2 code, and cancel pairing", async () => {
		const { main, spies } = await openDeviceLink(makeStatus({ running: true }));

		await fireEvent.click(await main.findByRole("button", { name: "기기 추가" }));
		expect(spies.createPairingSpy).toHaveBeenCalledTimes(1);

		const dialog = within(await screen.findByRole("dialog", { name: "새 기기 추가" }));
		// App QR SVG rendered with currentColor path
		const appQrImg = dialog.getByRole("img", { name: "기기 연결 QR 코드" });
		const appPath = appQrImg.querySelector("path");
		expect(appPath).not.toBeNull();
		expect(appPath?.getAttribute("fill")).toBe("currentColor");
		expect(appPath?.getAttribute("d")).toMatch(/^M\d+ \d+/);
		expect(dialog.getByText(/sandcastle-link:\/\/v1\?/)).toBeInTheDocument();

		// Countdown status shown
		expect(dialog.getByRole("status")).toHaveTextContent(/남은 시간 \d+:\d{2}/);

		// Browser tab: QR SVG, #p= fragment URL, TOFU/Tailscale note
		await fireEvent.click(dialog.getByRole("tab", { name: "브라우저" }));
		expect(dialog.getByText("https://192.168.0.12:48210/#p=pair-0194-abcd.browserboot123")).toBeInTheDocument();
		expect(dialog.getByRole("note")).toHaveTextContent(/TOFU/);
		expect(dialog.getByRole("note")).toHaveTextContent(/Tailscale HTTPS/);

		// Manual SPAKE2 tab: 6-digit code, pairingId, host addresses, port, and NO certificate fingerprint UI
		await fireEvent.click(dialog.getByRole("tab", { name: "6자리 코드" }));
		expect(dialog.getByTestId("spake2-code")).toHaveTextContent("482913");
		expect(dialog.getByText("pair-0194-abcd")).toBeInTheDocument();
		expect(dialog.getByText("192.168.0.12")).toBeInTheDocument();
		expect(dialog.getByText("48210")).toBeInTheDocument();
		expect(dialog.queryByText(/지문|fingerprint/i)).toBeNull();

		// Cancel pairing
		await fireEvent.click(dialog.getByRole("button", { name: "페어링 취소" }));
		await waitFor(() => expect(spies.cancelPairingSpy).toHaveBeenCalledTimes(1));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "새 기기 추가" })).toBeNull());
	});

	it("keeps PairDialog usable when a link is too long for any QR code (P1-17)", async () => {
		const { main, spies } = await openDeviceLink(makeStatus({ running: true }));
		const qrUri = "sandcastle-link://v1?payload=" + "x".repeat(900);
		const browserUrl = "https://192.168.0.12:48210/#p=" + "y".repeat(900);
		spies.createPairingSpy.mockResolvedValueOnce(makePairing({ qrUri, browserUrls: [browserUrl] }));
		await fireEvent.click(await main.findByRole("button", { name: "기기 추가" }));
		const dialog = within(await screen.findByRole("dialog", { name: "새 기기 추가" }));
		expect(dialog.queryByRole("img", { name: "기기 연결 QR 코드" })).toBeNull();
		expect(dialog.getByText(/QR 코드로 담기에 너무 깁니다/)).toBeInTheDocument();
		expect(dialog.getByText(qrUri)).toBeInTheDocument();
		expect(dialog.getByRole("button", { name: "링크 복사" })).toBeEnabled();

		await fireEvent.click(dialog.getByRole("tab", { name: "브라우저" }));
		expect(dialog.getByTestId("browser-code")).toHaveTextContent("730518");
		expect(dialog.getByText(/QR 코드로 담기에 너무 깁니다/)).toBeInTheDocument();
		expect(dialog.getByText(browserUrl)).toBeInTheDocument();

		await fireEvent.click(dialog.getByRole("tab", { name: "6자리 코드" }));
		expect(dialog.getByTestId("spake2-code")).toHaveTextContent("482913");
	});

	it("approves and rejects pending browser approval requests", async () => {
		const pending = {
			requestId: "req-browser-1",
			clientName: "Pixel Chrome",
			userAgent: "Mozilla/5.0 (Linux; Android 17) Chrome/135.0",
			remoteIp: "192.168.0.77",
			expiresAtMs: String(Date.now() + 60_000),
		};

		const first = await openDeviceLink(makeStatus({ running: true, pendingBrowser: pending }));
		const alert = within(await first.main.findByRole("alert", { name: "브라우저 연결 승인 요청" }));
		expect(alert.getByText("Pixel Chrome")).toBeInTheDocument();
		expect(alert.getByText("192.168.0.77")).toBeInTheDocument();
		expect(alert.getByText(/Chrome\/135\.0/)).toBeInTheDocument();

		await fireEvent.click(alert.getByRole("button", { name: "승인" }));
		await waitFor(() => expect(first.spies.approveBrowserSpy).toHaveBeenCalledWith("req-browser-1"));
		await waitFor(() => expect(first.main.queryByRole("alert", { name: "브라우저 연결 승인 요청" })).toBeNull());

		cleanup();

		const second = await openDeviceLink(makeStatus({ running: true, pendingBrowser: pending }));
		const alert2 = within(await second.main.findByRole("alert", { name: "브라우저 연결 승인 요청" }));
		await fireEvent.click(alert2.getByRole("button", { name: "거절" }));
		await waitFor(() => expect(second.spies.rejectBrowserSpy).toHaveBeenCalledWith("req-browser-1"));
		await waitFor(() => expect(second.main.queryByRole("alert", { name: "브라우저 연결 승인 요청" })).toBeNull());
	});

	it("displays connected peers and revokes a peer", async () => {
		const { main, spies } = await openDeviceLink(
			makeStatus({
				running: true,
				peers: [
					{
						peerId: "peer-1",
						name: "Galaxy S25",
						kind: "app",
						role: "manage",
						createdAtMs: String(Date.now() - 300_000),
						lastSeenAtMs: String(Date.now() - 5_000),
						userAgent: null,
						remoteIp: "192.168.0.44",
					},
					{
						peerId: "peer-2",
						name: "iPad Safari",
						kind: "browser",
						role: "chat",
						createdAtMs: String(Date.now() - 120_000),
						lastSeenAtMs: String(Date.now() - 10_000),
						userAgent: "Safari",
						remoteIp: "192.168.0.45",
					},
				],
			}),
		);

		const galaxyItem = within((await main.findByText("Galaxy S25")).closest("li")!);
		const ipadItem = within(main.getByText("iPad Safari").closest("li")!);
		expect(galaxyItem.getByText("앱")).toBeInTheDocument();
		expect(galaxyItem.getByText("편집 포함 (앱)")).toBeInTheDocument();
		expect(ipadItem.getByText("브라우저")).toBeInTheDocument();
		expect(ipadItem.getByText("대화 전용")).toBeInTheDocument();

		await fireEvent.click(galaxyItem.getByRole("button", { name: "연결 끊기" }));

		await waitFor(() => expect(spies.revokePeerSpy).toHaveBeenCalledWith("peer-1"));
		await waitFor(() => expect(main.queryByText("Galaxy S25")).toBeNull());
		expect(main.getByText("iPad Safari")).toBeInTheDocument();
	});

	it("supports client QR URI pairing, 6-digit code pairing, pinging, and forgetting saved hosts", async () => {
		const { main, spies } = await openDeviceLink();

		// 1. Pair by link
		let dialog = await openConnect(main);
		await fireEvent.input(dialog.getByLabelText("연결 링크"), {
			target: { value: "sandcastle-link://v1?hostName=Studio+PC&port=48210" },
		});
		await fireEvent.click(dialog.getByRole("button", { name: "링크로 연결" }));

		await waitFor(() =>
			expect(spies.pairQrSpy).toHaveBeenCalledWith("sandcastle-link://v1?hostName=Studio+PC&port=48210", "My Desktop"),
		);
		expect(await main.findByText("Studio PC")).toBeInTheDocument();
		await waitFor(() => expect(document.querySelector("dialog [role=dialog]")).toBeNull());

		// 2. Pair with the 6-digit code
		dialog = await openConnect(main);
		await fireEvent.input(dialog.getByLabelText("기기 주소 (IP)"), { target: { value: "192.168.0.99" } });
		await fireEvent.input(dialog.getByLabelText("포트"), { target: { value: "48210" } });
		await fireEvent.input(dialog.getByLabelText("페어링 ID"), { target: { value: "pair-9999" } });
		await fireEvent.input(dialog.getByLabelText("6자리 코드"), { target: { value: "123456" } });
		await fireEvent.click(dialog.getByText("코드로 연결"));

		await waitFor(() =>
			expect(spies.pairManualSpy).toHaveBeenCalledWith({
				address: "192.168.0.99",
				port: 48210,
				pairingId: "pair-9999",
				code: "123456",
				clientName: "My Desktop",
			}),
		);
		expect(await main.findByText("Bedroom PC")).toBeInTheDocument();
		await waitFor(() => expect(document.querySelector("dialog [role=dialog]")).toBeNull());

		// 3. Ping the first saved host
		await fromMenu(main, "Studio PC", "연결 확인");
		await waitFor(() => expect(spies.pingHostSpy).toHaveBeenCalledWith("host-qr-1"));
		expect(await main.findAllByText("Studio PC 응답 정상 (대화 전용)")).not.toHaveLength(0);

		// 4. Forget it
		await fromMenu(main, "Studio PC", "잊기");
		await waitFor(() => expect(spies.forgetHostSpy).toHaveBeenCalledWith("host-qr-1"));
		await waitFor(() => expect(main.queryByText("Studio PC")).toBeNull());
		expect(main.getByText("Bedroom PC")).toBeInTheDocument();
	});

	it("shows the short browser address and 6-digit browser code beside the QR for camera-less PCs", async () => {
		const { main } = await openDeviceLink(makeStatus({ running: true }));
		await fireEvent.click(await main.findByRole("button", { name: "기기 추가" }));
		const dialog = within(await screen.findByRole("dialog", { name: "새 기기 추가" }));
		await fireEvent.click(dialog.getByRole("tab", { name: "브라우저" }));

		expect(dialog.getByTestId("browser-code")).toHaveTextContent("730518");
		expect(dialog.getByTestId("browser-short-url")).toHaveTextContent(/^https:\/\/192\.168\.0\.12:48210\/$/);
		expect(dialog.getByText("https://192.168.0.12:48210/#p=pair-0194-abcd.browserboot123")).toBeInTheDocument();
		expect(dialog.getByRole("img", { name: "기기 연결 QR 코드" })).toBeInTheDocument();

		const writeText = vi.fn().mockResolvedValue(undefined);
		Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
		await fireEvent.click(within(dialog.getByTestId("browser-code").parentElement!).getByRole("button", { name: "복사" }));
		await waitFor(() => expect(writeText).toHaveBeenCalledWith("730518"));
	});

	it("edits a saved host's IP list and port without re-pairing", async () => {
		const saved = {
			hostId: "host-1",
			hostName: "Studio PC",
			addresses: ["192.168.0.50", "10.0.0.5"],
			port: 48210,
			spkiSha256Hex: "b".repeat(64),
			role: "manage" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		const { main, transport } = await openDeviceLink(makeStatus({ hosts: [saved] }));
		const update = vi.spyOn(transport.commands, "deviceLinkUpdateHostAddressesV1").mockImplementation(async input => ({
			...saved,
			addresses: input.addresses,
			port: input.port ?? saved.port,
		}));

		await fromMenu(main, "Studio PC", "IP 주소 편집");
		const editor = within(main.getByRole("group", { name: "Studio PC 주소" }));
		expect(editor.getByText("기본")).toBeInTheDocument();

		await fireEvent.input(editor.getByLabelText("새 IP 주소"), { target: { value: "https://100.101.102.103" } });
		await fireEvent.click(editor.getByRole("button", { name: "추가" }));
		expect(editor.getByRole("alert")).toHaveTextContent(/IP 주소만/);

		await fireEvent.input(editor.getByLabelText("새 IP 주소"), { target: { value: " 100.101.102.103 " } });
		await fireEvent.click(editor.getByRole("button", { name: "추가" }));
		const tailscaleRow = within(editor.getByText("100.101.102.103").closest("li")!);
		await fireEvent.click(tailscaleRow.getByRole("button", { name: "맨 앞으로" }));
		await fireEvent.click(editor.getByRole("button", { name: "192.168.0.50 삭제" }));
		await fireEvent.input(editor.getByLabelText("포트"), { target: { value: "48300" } });
		await fireEvent.click(editor.getByRole("button", { name: "저장" }));

		await waitFor(() =>
			expect(update).toHaveBeenCalledWith({ hostId: "host-1", addresses: ["100.101.102.103", "10.0.0.5"], port: 48300 }),
		);
		await waitFor(() => expect(main.queryByRole("group", { name: "Studio PC 주소" })).toBeNull());
	});

	it("finds hosts on the same Wi-Fi: applies a saved host's new IP and fills manual pairing for a new one", async () => {
		const saved = {
			hostId: "host-1",
			hostName: "Studio PC",
			addresses: ["192.168.0.50"],
			port: 48210,
			spkiSha256Hex: "ab".repeat(32),
			role: "manage" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		const { main, transport } = await openDeviceLink(makeStatus({ hosts: [saved] }));
		vi.spyOn(transport.commands, "deviceLinkDiscoverLanV1").mockResolvedValue([
			{ hostName: "Studio PC", addresses: ["192.168.0.77"], port: 48210, spkiPrefix: "ab".repeat(8) },
			{ hostName: "Living Room", addresses: ["192.168.0.88"], port: 48400, spkiPrefix: "cd".repeat(8) },
		]);
		const update = vi.spyOn(transport.commands, "deviceLinkUpdateHostAddressesV1").mockResolvedValue({ ...saved, addresses: ["192.168.0.50", "192.168.0.77"] });
		const probe = vi.spyOn(transport.commands, "deviceLinkProbeHostAddressV1").mockResolvedValue({ hostName: "Studio PC", role: "manage" } as never);

		const dialog = await openConnect(main);
		const discover = within(dialog.getByRole("region", { name: "같은 Wi-Fi에서 찾기" }));
		await fireEvent.click(discover.getByRole("button", { name: "찾기" }));
		const studio = within((await discover.findByText("Studio PC")).closest("li")!);
		expect(studio.getByText("연결한 적 있음")).toBeInTheDocument();
		await fireEvent.click(studio.getByRole("button", { name: "이 IP 적용" }));
		await waitFor(() =>
			expect(update).toHaveBeenCalledWith({ hostId: "host-1", addresses: ["192.168.0.50", "192.168.0.77"], port: null }),
		);
		expect(probe).toHaveBeenCalledWith("host-1", "192.168.0.77", 48210);
		expect(probe.mock.invocationCallOrder[0]).toBeLessThan(update.mock.invocationCallOrder[0]);
		await waitFor(() => expect(toasts.some(toast => toast.text.includes("고정된 보안 연결로 닿았습니다"))).toBe(true));

		const living = within(discover.getByText("Living Room").closest("li")!);
		await fireEvent.click(living.getByRole("button", { name: "이 기기에 연결" }));
		expect(dialog.getByLabelText("기기 주소 (IP)")).toHaveValue("192.168.0.88");
		expect(dialog.getByLabelText("포트")).toHaveValue(48400);
	});

	it("asks the pinned host at the suggested address and port first and saves nothing when it does not answer (P1-12)", async () => {
		const saved = {
			hostId: "host-1",
			hostName: "Studio PC",
			addresses: ["192.168.0.50"],
			port: 48210,
			spkiSha256Hex: "ab".repeat(32),
			role: "manage" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		const { main, transport } = await openDeviceLink(makeStatus({ hosts: [saved] }));
		vi.spyOn(transport.commands, "deviceLinkDiscoverLanV1").mockResolvedValue([{ hostName: "Studio PC", addresses: ["192.168.0.66", "192.168.0.67"], port: 49999, spkiPrefix: "ab".repeat(8) }]);
		const update = vi.spyOn(transport.commands, "deviceLinkUpdateHostAddressesV1");
		const ping = vi.spyOn(transport.commands, "deviceLinkPingHostV1");
		const probe = vi.spyOn(transport.commands, "deviceLinkProbeHostAddressV1").mockRejectedValue({ code: "LINK_UNREACHABLE", message: "", retryable: true });

		const dialog = await openConnect(main);
		const discover = within(dialog.getByRole("region", { name: "같은 Wi-Fi에서 찾기" }));
		await fireEvent.click(discover.getByRole("button", { name: "찾기" }));
		const studio = within((await discover.findByText("Studio PC")).closest("li")!);
		await fireEvent.click(studio.getByRole("button", { name: "이 IP 적용" }));
		await waitFor(() => expect(toasts.some(toast => toast.text.includes("저장된 주소를 그대로 두었습니다"))).toBe(true));
		expect(probe.mock.calls).toEqual([
			["host-1", "192.168.0.66", 49999],
			["host-1", "192.168.0.67", 49999],
		]);
		expect(update).not.toHaveBeenCalled();
		expect(ping).not.toHaveBeenCalled();
	});

	it("saves only the suggested addresses where the pinned host answered (P1-12)", async () => {
		const saved = {
			hostId: "host-1",
			hostName: "Studio PC",
			addresses: ["192.168.0.50"],
			port: 48210,
			spkiSha256Hex: "ab".repeat(32),
			role: "manage" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		const { main, transport } = await openDeviceLink(makeStatus({ hosts: [saved] }));
		vi.spyOn(transport.commands, "deviceLinkDiscoverLanV1").mockResolvedValue([{ hostName: "Studio PC", addresses: ["192.168.0.66", "192.168.0.67"], port: 49999, spkiPrefix: "ab".repeat(8) }]);
		const update = vi.spyOn(transport.commands, "deviceLinkUpdateHostAddressesV1").mockImplementation(async input => ({ ...saved, addresses: input.addresses, port: input.port ?? saved.port }));
		vi.spyOn(transport.commands, "deviceLinkProbeHostAddressV1").mockImplementation(async (_, address) => {
			if (address === "192.168.0.66") throw { code: "LINK_UNREACHABLE", message: "", retryable: true };
			return { hostName: "Studio PC", role: "manage" } as never;
		});

		const dialog = await openConnect(main);
		const discover = within(dialog.getByRole("region", { name: "같은 Wi-Fi에서 찾기" }));
		await fireEvent.click(discover.getByRole("button", { name: "찾기" }));
		const studio = within((await discover.findByText("Studio PC")).closest("li")!);
		await fireEvent.click(studio.getByRole("button", { name: "이 IP 적용" }));
		await waitFor(() => expect(update).toHaveBeenCalledTimes(1));
		expect(update.mock.calls[0][0]).toEqual({ hostId: "host-1", addresses: ["192.168.0.50", "192.168.0.67"], port: 49999 });
	});

	it("does not move a host with 16 saved addresses to a new port when the answering address has no room (P1-12)", async () => {
		const saved = {
			hostId: "host-1",
			hostName: "Studio PC",
			addresses: Array.from({ length: 16 }, (_, i) => `192.168.0.${10 + i}`),
			port: 48210,
			spkiSha256Hex: "ab".repeat(32),
			role: "manage" as const,
			pairedAtMs: String(Date.now()),
			lastConnectedMs: String(Date.now()),
		};
		const { main, transport } = await openDeviceLink(makeStatus({ hosts: [saved] }));
		vi.spyOn(transport.commands, "deviceLinkDiscoverLanV1").mockResolvedValue([{ hostName: "Studio PC", addresses: ["192.168.0.99"], port: 49999, spkiPrefix: "ab".repeat(8) }]);
		const update = vi.spyOn(transport.commands, "deviceLinkUpdateHostAddressesV1");
		const probe = vi.spyOn(transport.commands, "deviceLinkProbeHostAddressV1").mockResolvedValue({ hostName: "Studio PC", role: "manage" } as never);

		const dialog = await openConnect(main);
		const discover = within(dialog.getByRole("region", { name: "같은 Wi-Fi에서 찾기" }));
		await fireEvent.click(discover.getByRole("button", { name: "찾기" }));
		const studio = within((await discover.findByText("Studio PC")).closest("li")!);
		await fireEvent.click(studio.getByRole("button", { name: "이 IP 적용" }));
		await waitFor(() => expect(toasts.some(toast => toast.text.includes("저장된 주소가 이미 16개입니다"))).toBe(true));
		expect(probe).toHaveBeenCalledWith("host-1", "192.168.0.99", 49999);
		expect(update).not.toHaveBeenCalled();
		expect(saved.port).toBe(48210);
		expect(toasts.some(toast => toast.text.includes("고정된 보안 연결로 닿았습니다"))).toBe(false);
	});

	it("makes this PC the LAN sync hub by pointing sync at the Device Link mailbox", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "deviceLinkStatusV1").mockResolvedValue(makeStatus({ running: true }));
		vi.spyOn(transport.commands, "deviceLinkHostMailboxPathV1").mockResolvedValue({ mailboxPath: "C:\\Sandcastle\\device_link\\sync_mailbox", mailboxId: "box-1" });
		const configure = vi.spyOn(transport.commands, "syncConfigureV1");
		render(App, { transport });
		await screen.findByRole("navigation", { name: "화면" });
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		await main.findByRole("heading", { name: "기기 연결", level: 2 });

		await fireEvent.click(await main.findByRole("button", { name: "이 PC를 허브로" }));
		await waitFor(() =>
			expect(configure).toHaveBeenCalledWith({ targetKind: "folder", folderPath: "C:\\Sandcastle\\device_link\\sync_mailbox" }),
		);
		expect(await main.findByText("허브 사용 중")).toBeInTheDocument();
	});
});
