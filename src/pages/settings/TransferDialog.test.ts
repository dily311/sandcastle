import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
	LinkStatusV1_Serialize as LinkStatus,
	LinkTransferV1_Serialize as LinkTransfer,
	ProviderProfileV1_Serialize as ProviderProfileV1,
} from "$/lib/bindings";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import App from "../../app/App.svelte";
import { setNarrow } from "../../../vitest.setup";

const SAVED_HOST = {
	hostId: "host-pc-1",
	hostName: "Living Room PC",
	addresses: ["192.168.0.20"],
	port: 48210,
	spkiSha256Hex: "a".repeat(64),
	role: "manage" as const,
	pairedAtMs: String(Date.now() - 60_000),
	lastConnectedMs: String(Date.now() - 5_000),
};

const PROFILES: ProviderProfileV1[] = [
	{
		id: "prof-openai",
		name: "OpenAI Main",
		providerKind: "openai",
		baseUrl: "https://api.openai.com/v1",
		defaultModel: "gpt-4.1",
		hasSecret: true,
		maxContextTokens: 128000,
		maxOutputTokens: 4096,
		enabled: true,
		createdAtMs: "1000",
		updatedAtMs: "1000",
		apiKeys: [],
		activeKeyId: null,
	},
	{
		id: "prof-claude",
		name: "Claude Secondary",
		providerKind: "claude",
		baseUrl: "https://api.anthropic.com",
		defaultModel: "claude-sonnet-4-5",
		hasSecret: false,
		maxContextTokens: 200000,
		maxOutputTokens: 4096,
		enabled: true,
		createdAtMs: "1000",
		updatedAtMs: "1000",
		apiKeys: [],
		activeKeyId: null,
	},
];

function makeStatus(overrides: Partial<LinkStatus> = {}): LinkStatus {
	return {
		running: true,
		hostName: "My Desktop",
		interfaces: ["192.168.0.12"],
		lastBindAddrs: ["192.168.0.12"],
		fixedPort: 48210,
		fixedViewPort: 48211,
		defaultRole: "manage",
		spkiSha256: "f".repeat(64),
		peers: [],
		pendingBrowser: null,
		hosts: [SAVED_HOST],
		...overrides,
	};
}

function makeTransfer(overrides: Partial<LinkTransfer> = {}): LinkTransfer {
	return {
		sessionId: "sess-1",
		peerId: SAVED_HOST.hostId,
		peerName: SAVED_HOST.hostName,
		localHost: false,
		direction: "download_to_client",
		stage: "receiving",
		committedOffset: String(512 * 1024),
		byteLen: String(1024 * 1024),
		archiveSha256: "0123456789abcdef".repeat(4),
		hostDbBytes: String(256 * 1024),
		stories: 4,
		people: 7,
		events: 120,
		libraries: 9,
		blobs: 15,
		pendingSecrets: null,
		error: null,
		restored: false,
		...overrides,
	};
}

beforeEach(() => {
	history.replaceState(null, "", "#/settings/link");
	localStorage.clear();
	setNarrow(false);
});

afterEach(() => {
	cleanup();
	toasts.length = 0;
});

async function setup(initialTransfers: LinkTransfer[] = [], statusOverrides: Partial<LinkStatus> = {}) {
	let currentTransfers = structuredClone(initialTransfers);
	const transport = createMockTransport();

	vi.spyOn(transport.commands, "deviceLinkStatusV1").mockResolvedValue(makeStatus(statusOverrides));
	vi.spyOn(transport.commands, "deviceLinkTransferStatusV1").mockImplementation(async () => structuredClone(currentTransfers));
	vi.spyOn(transport.commands, "providerListProfilesV1").mockResolvedValue(structuredClone(PROFILES));

	const startDownloadSpy = vi.spyOn(transport.commands, "deviceLinkStartDownloadTransferV1").mockImplementation(async () => {
		currentTransfers = [makeTransfer()];
		return "sess-1";
	});
	const startUploadSpy = vi.spyOn(transport.commands, "deviceLinkStartUploadTransferV1").mockImplementation(async () => {
		currentTransfers = [
			makeTransfer({
				sessionId: "sess-up-1",
				direction: "upload_to_host",
				stage: "awaiting_host_approval",
				committedOffset: String(1024 * 1024),
			}),
		];
		return "sess-up-1";
	});
	const cancelTransferSpy = vi.spyOn(transport.commands, "deviceLinkCancelTransferV1").mockImplementation(async id => {
		currentTransfers = currentTransfers.map(item => (item.sessionId === id ? { ...item, stage: "cancelled" } : item));
		return null;
	});
	const approveRestoreSpy = vi.spyOn(transport.commands, "deviceLinkApproveUploadRestoreV1").mockImplementation(async id => {
		currentTransfers = currentTransfers.map(item => (item.sessionId === id ? { ...item, stage: "approved" } : item));
		return null;
	});
	const rejectRestoreSpy = vi.spyOn(transport.commands, "deviceLinkRejectUploadRestoreV1").mockImplementation(async id => {
		currentTransfers = currentTransfers.map(item => (item.sessionId === id ? { ...item, stage: "cancelled" } : item));
		return null;
	});
	const requestSecretsDownloadSpy = vi.spyOn(transport.commands, "deviceLinkRequestSecretsDownloadV1").mockResolvedValue(null);
	const uploadSecretsSpy = vi.spyOn(transport.commands, "deviceLinkUploadSecretsV1").mockResolvedValue(null);
	const approveSecretsGrantSpy = vi.spyOn(transport.commands, "deviceLinkApproveSecretsGrantV1").mockImplementation(async () => {
		currentTransfers = currentTransfers.map(item => ({ ...item, pendingSecrets: null }));
		return null;
	});
	const rejectSecretsGrantSpy = vi.spyOn(transport.commands, "deviceLinkRejectSecretsGrantV1").mockImplementation(async () => {
		currentTransfers = currentTransfers.map(item => ({ ...item, pendingSecrets: null }));
		return null;
	});
	const approveSecretsUploadSpy = vi.spyOn(transport.commands, "deviceLinkApproveSecretsUploadV1").mockImplementation(async () => {
		currentTransfers = currentTransfers.map(item => ({ ...item, pendingSecrets: null }));
		return null;
	});
	const rejectSecretsUploadSpy = vi.spyOn(transport.commands, "deviceLinkRejectSecretsUploadV1").mockImplementation(async () => {
		currentTransfers = currentTransfers.map(item => ({ ...item, pendingSecrets: null }));
		return null;
	});

	render(App, { transport });
	await screen.findByRole("navigation", { name: "화면" });
	const main = within(await screen.findByRole("dialog", { name: "설정" }));
	await main.findByRole("heading", { name: "기기 연결", level: 2 });

	return {
		main,
		setTransfers: (next: LinkTransfer[]) => {
			currentTransfers = structuredClone(next);
		},
		spies: {
			startDownloadSpy,
			startUploadSpy,
			cancelTransferSpy,
			approveRestoreSpy,
			rejectRestoreSpy,
			requestSecretsDownloadSpy,
			uploadSecretsSpy,
			approveSecretsGrantSpy,
			rejectSecretsGrantSpy,
			approveSecretsUploadSpy,
			rejectSecretsUploadSpy,
		},
		transport,
	};
}

describe("Phase 2 — Mode A Direct Data Transfer UI", () => {
	it("defaults transferSecrets OFF, requires confirmReplace for replace mode, shows progress, and supports cancel", async () => {
		const { main, spies } = await setup();

		await fireEvent.click(await main.findByRole("button", { name: "데이터 이전" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Living Room PC/ }));

		// Verify default OFF for both switches
		const settingsSwitch = dialog.getByRole("switch", { name: "비민감 앱 설정 함께 이관" });
		const secretsSwitch = dialog.getByRole("switch", { name: "API 키 함께 이관 (호스트 승인 필요)" });
		expect(settingsSwitch).not.toBeChecked();
		expect(secretsSwitch).not.toBeChecked();

		// Turn on non-sensitive settings, switch to replace mode -> start button must be disabled until confirmReplace checked
		await fireEvent.click(settingsSwitch);
		await fireEvent.click(dialog.getByRole("radio", { name: "교체 (현재 데이터 덮어쓰기)" }));
		const startBtn = dialog.getByRole("button", { name: "이 기기로 받기 시작" });
		expect(startBtn).toBeDisabled();

		await fireEvent.click(dialog.getByRole("checkbox", { name: /덮어쓰는 것을 확인/ }));
		expect(startBtn).toBeEnabled();

		await fireEvent.click(startBtn);
		await waitFor(() =>
			expect(spies.startDownloadSpy).toHaveBeenCalledWith({
				hostId: SAVED_HOST.hostId,
				mode: "replace",
				confirmReplace: true,
				transferSettings: true,
				transferSecrets: false,
			}),
		);

		// Live progress card: stage badge, byte progress, manifest summary, estimated space
		const progress = within(await dialog.findByRole("region", { name: "진행 상태" }));
		expect(progress.getByText("전송 중")).toBeInTheDocument();
		expect(progress.getByText("512 KB / 1.0 MB (50%)")).toBeInTheDocument();
		expect(progress.getByText(/이야기 4 · 인물 7 · 메시지 120 · 라이브러리 9 · 파일 15/)).toBeInTheDocument();
		expect(progress.getByText(/필요 여유 공간 추정: 2\.3 MB/)).toBeInTheDocument();

		// Cancel transfer
		await fireEvent.click(progress.getByRole("button", { name: "이전 취소" }));
		await waitFor(() => expect(spies.cancelTransferSpy).toHaveBeenCalledWith("sess-1"));
		expect(await progress.findByText("취소됨")).toBeInTheDocument();
	});

	it("supports retry/resume on failed transfer and post-restore secrets download with waiting-for-host indicator", async () => {
		const { main, setTransfers, spies } = await setup();

		let resolveSecrets!: () => void;
		spies.requestSecretsDownloadSpy.mockImplementation(
			() =>
				new Promise<null>(resolve => {
					resolveSecrets = () => resolve(null);
				}),
		);
		spies.startDownloadSpy
			.mockImplementationOnce(async () => {
				setTransfers([
					makeTransfer({
						sessionId: "sess-dl-done",
						stage: "failed",
						error: "LINK_INTERRUPTED",
					}),
				]);
				return "sess-dl-done";
			})
			.mockImplementationOnce(async () => {
				setTransfers([
					makeTransfer({
						sessionId: "sess-dl-done",
						stage: "committed",
						committedOffset: String(1024 * 1024),
						error: null,
					}),
				]);
				return "sess-dl-done";
			});

		await fireEvent.click(await main.findByRole("button", { name: "데이터 이전" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Living Room PC/ }));

		// First attempt fails -> Retry / Resume button appears
		await fireEvent.click(dialog.getByRole("button", { name: "이 기기로 받기 시작" }));
		const retryBtn = await dialog.findByRole("button", { name: "다시 시도 / 이어받기" });
		await fireEvent.click(retryBtn);

		const secretsSection = within(await dialog.findByRole("region", { name: "API 키 가져오기 (선택)" }));
		const reqBtn = secretsSection.getByRole("button", { name: "선택한 API 키 요청" });
		expect(reqBtn).toBeDisabled();

		await fireEvent.click(secretsSection.getByRole("checkbox", { name: /OpenAI Main/ }));
		expect(reqBtn).toBeEnabled();
		await fireEvent.click(reqBtn);

		expect(await secretsSection.findByRole("status")).toHaveTextContent("호스트 승인 대기 중 (60초)…");
		expect(spies.requestSecretsDownloadSpy).toHaveBeenCalledWith("sess-dl-done", ["prof-openai"]);

		resolveSecrets();
		await waitFor(() => expect(secretsSection.queryByRole("status")).toBeNull());
	});

	it("supports upload transfer (awaiting host approval notice) and confirmed post-upload API key export", async () => {
		const { main, setTransfers, spies } = await setup();
		spies.startUploadSpy.mockImplementationOnce(async () => {
			setTransfers([
				makeTransfer({
					sessionId: "sess-up-done",
					direction: "upload_to_host",
					stage: "committed",
					committedOffset: String(1024 * 1024),
				}),
			]);
			return "sess-up-done";
		});

		await fireEvent.click(await main.findByRole("button", { name: "데이터 이전" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Living Room PC/ }));

		await fireEvent.click(dialog.getByRole("radio", { name: "호스트로 보내기" }));
		expect(dialog.getByRole("note")).toHaveTextContent(/호스트 승인 대기/);

		await fireEvent.click(dialog.getByRole("button", { name: "호스트로 보내기 시작" }));
		await waitFor(() => expect(spies.startUploadSpy).toHaveBeenCalledWith(SAVED_HOST.hostId));

		// Post-upload API key export requires explicit checkbox confirmation and only lists profiles with secrets
		const exportSection = within(await dialog.findByRole("region", { name: "API 키 호스트로 보내기 (선택 · 기본 꺼짐)" }));
		expect(exportSection.queryByRole("checkbox", { name: /Claude Secondary/ })).toBeNull();
		const sendKeysBtn = exportSection.getByRole("button", { name: "선택한 API 키 보내기" });
		expect(sendKeysBtn).toBeDisabled();

		await fireEvent.click(exportSection.getByRole("checkbox", { name: /OpenAI Main/ }));
		expect(sendKeysBtn).toBeDisabled();

		await fireEvent.click(exportSection.getByRole("checkbox", { name: /반출하는 것을 확인/ }));
		expect(sendKeysBtn).toBeEnabled();

		await fireEvent.click(sendKeysBtn);
		await waitFor(() => expect(spies.uploadSecretsSpy).toHaveBeenCalledWith("sess-up-done", ["prof-openai"], true));
	});

	it("renders host pending upload restore approval card with replace confirmation and approve/reject actions", async () => {
		const pendingUpload = makeTransfer({
			sessionId: "host-up-1",
			peerId: "peer-phone",
			peerName: "Galaxy S25",
			localHost: true,
			direction: "upload_to_host",
			stage: "awaiting_host_approval",
			committedOffset: String(2 * 1024 * 1024),
			byteLen: String(2 * 1024 * 1024),
		});

		const first = await setup([pendingUpload]);
		const card = within(await first.main.findByRole("alert", { name: "업로드된 데이터 복원 승인 요청" }));
		expect(card.getByText(/Galaxy S25/)).toBeInTheDocument();
		expect(card.getByText("2.0 MB")).toBeInTheDocument();
		expect(card.getByText("0123456789abcdef")).toBeInTheDocument();

		// Switching to replace disables approve until confirmReplace checked
		await fireEvent.click(card.getByRole("radio", { name: "교체 (현재 데이터 덮어쓰기)" }));
		const approveBtn = card.getByRole("button", { name: "복원 승인" });
		expect(approveBtn).toBeDisabled();

		await fireEvent.click(card.getByRole("checkbox", { name: /덮어쓰는 것을 확인/ }));
		expect(approveBtn).toBeEnabled();

		await fireEvent.click(approveBtn);
		await waitFor(() => expect(first.spies.approveRestoreSpy).toHaveBeenCalledWith("host-up-1", "replace", true));

		// Active host transfer progress group is also rendered
		expect(first.main.getByText("진행 중인 데이터 이전")).toBeInTheDocument();

		cleanup();

		const second = await setup([pendingUpload]);
		const card2 = within(await second.main.findByRole("alert", { name: "업로드된 데이터 복원 승인 요청" }));
		await fireEvent.click(card2.getByRole("button", { name: "거절" }));
		await waitFor(() => expect(second.spies.rejectRestoreSpy).toHaveBeenCalledWith("host-up-1"));
	});

	it("renders host pending secrets grant and secrets upload approval cards with approve/reject actions", async () => {
		const grantTransfer = makeTransfer({
			sessionId: "host-dl-1",
			peerId: "peer-phone",
			peerName: "Galaxy S25",
			localHost: true,
			direction: "download_to_client",
			stage: "committed",
			pendingSecrets: {
				grantId: "grant-dl-1",
				stage: "awaiting_host_grant_approval",
				profiles: [{ profileId: "prof-openai", name: "OpenAI Main", boundTarget: "https://api.openai.com/v1" }],
				expiresAtMs: String(Date.now() + 55_000),
			},
		});
		const uploadSecretTransfer = makeTransfer({
			sessionId: "host-up-2",
			peerId: "peer-tablet",
			peerName: "Galaxy Tab",
			localHost: true,
			direction: "upload_to_host",
			stage: "committed",
			pendingSecrets: {
				grantId: "grant-up-2",
				stage: "awaiting_host_secrets_approval",
				profiles: [{ profileId: "prof-vertex", name: "Vertex AI", boundTarget: "vertex:us-central1:my-proj" }],
				expiresAtMs: String(Date.now() + 50_000),
			},
		});

		const { main, spies } = await setup([grantTransfer, uploadSecretTransfer]);

		const grantCard = within(await main.findByRole("alert", { name: "API 키 반출 승인 요청 (60초)" }));
		expect(grantCard.getByText("OpenAI Main")).toBeInTheDocument();
		expect(grantCard.getByText("https://api.openai.com/v1")).toBeInTheDocument();
		expect(grantCard.getByText(/남은 시간 \d+:\d{2}/)).toBeInTheDocument();

		const uploadCard = within(await main.findByRole("alert", { name: "API 키 수신 및 반영 승인 요청" }));
		expect(uploadCard.getByText("Vertex AI")).toBeInTheDocument();
		expect(uploadCard.getByText("vertex:us-central1:my-proj")).toBeInTheDocument();

		await fireEvent.click(grantCard.getByRole("button", { name: "키 전송 승인" }));
		await waitFor(() => expect(spies.approveSecretsGrantSpy).toHaveBeenCalledWith("grant-dl-1"));

		cleanup();

		const second = await setup([grantTransfer, uploadSecretTransfer]);
		const grantCard2 = within(await second.main.findByRole("alert", { name: "API 키 반출 승인 요청 (60초)" }));
		await fireEvent.click(grantCard2.getByRole("button", { name: "거절" }));
		await waitFor(() => expect(second.spies.rejectSecretsGrantSpy).toHaveBeenCalledWith("grant-dl-1"));

		cleanup();

		const third = await setup([uploadSecretTransfer]);
		const uploadCard3 = within(await third.main.findByRole("alert", { name: "API 키 수신 및 반영 승인 요청" }));
		await fireEvent.click(uploadCard3.getByRole("button", { name: "키 승인 및 반영" }));
		await waitFor(() => expect(third.spies.approveSecretsUploadSpy).toHaveBeenCalledWith("grant-up-2"));

		cleanup();

		const fourth = await setup([uploadSecretTransfer]);
		const uploadCard4 = within(await fourth.main.findByRole("alert", { name: "API 키 수신 및 반영 승인 요청" }));
		await fireEvent.click(uploadCard4.getByRole("button", { name: "거절" }));
		await waitFor(() => expect(fourth.spies.rejectSecretsUploadSpy).toHaveBeenCalledWith("grant-up-2"));
	});

	it("keeps polling through finalizing without a cancel button, and shows a restored-but-not-finished failure", async () => {
		const { main, setTransfers, spies } = await setup();
		spies.startDownloadSpy.mockImplementationOnce(async () => {
			setTransfers([makeTransfer({ stage: "finalizing", committedOffset: String(1024 * 1024), restored: true })]);
			return "sess-1";
		});

		await fireEvent.click(await main.findByRole("button", { name: "데이터 이전" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Living Room PC/ }));
		await fireEvent.click(dialog.getByRole("switch", { name: "비민감 앱 설정 함께 이관" }));
		await fireEvent.click(dialog.getByRole("button", { name: "이 기기로 받기 시작" }));

		expect(await dialog.findByText("설정과 키 받는 중…")).toBeInTheDocument();
		expect(dialog.getByText(/이야기는 복원했습니다/)).toBeInTheDocument();
		expect(dialog.queryByRole("button", { name: "이전 취소" })).toBeNull();

		setTransfers([makeTransfer({ stage: "failed", committedOffset: String(1024 * 1024), error: "LINK_UNREACHABLE", restored: true })]);
		expect(await dialog.findByText(/이야기는 복원했지만 설정이나 키를 받지 못했습니다/, {}, { timeout: 3000 })).toBeInTheDocument();
		expect(dialog.queryByRole("button", { name: "다시 시도 / 이어받기" })).toBeNull();
		await waitFor(() => expect(toasts.some(toast => toast.text.includes("이야기는 복원했지만"))).toBe(true));
	});

	it("reports completion only once finalizing turns committed", async () => {
		const { main, setTransfers, spies } = await setup();
		spies.startDownloadSpy.mockImplementationOnce(async () => {
			setTransfers([makeTransfer({ stage: "finalizing", committedOffset: String(1024 * 1024), restored: true })]);
			return "sess-1";
		});
		await fireEvent.click(await main.findByRole("button", { name: "데이터 이전" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Living Room PC/ }));
		await fireEvent.click(dialog.getByRole("button", { name: "이 기기로 받기 시작" }));
		await dialog.findByText("설정과 키 받는 중…");
		expect(toasts.some(toast => toast.text === "데이터 수신 및 복원이 완료되었습니다.")).toBe(false);

		setTransfers([makeTransfer({ stage: "committed", committedOffset: String(1024 * 1024), restored: true })]);
		await waitFor(() => expect(toasts.some(toast => toast.text === "데이터 수신 및 복원이 완료되었습니다.")).toBe(true), { timeout: 3000 });
	});

	it("treats a failure right after the restore as restored even when no poll saw finalizing", async () => {
		const { main, setTransfers, spies, transport } = await setup();
		const reread = vi.spyOn(transport.commands, "storyListV1");
		spies.startDownloadSpy.mockImplementationOnce(async () => {
			setTransfers([makeTransfer({ stage: "failed", committedOffset: String(1024 * 1024), error: "LINK_UNREACHABLE", restored: true })]);
			return "sess-1";
		});
		await fireEvent.click(await main.findByRole("button", { name: "데이터 이전" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Living Room PC/ }));
		const before = reread.mock.calls.length;
		await fireEvent.click(dialog.getByRole("button", { name: "이 기기로 받기 시작" }));
		expect(await dialog.findByText(/이야기는 복원했지만 설정이나 키를 받지 못했습니다/, {}, { timeout: 3000 })).toBeInTheDocument();
		expect(dialog.queryByRole("button", { name: "다시 시도 / 이어받기" })).toBeNull();
		await waitFor(() => expect(toasts.some(toast => toast.text.includes("이야기는 복원했지만"))).toBe(true));
		await waitFor(() => expect(reread.mock.calls.length).toBeGreaterThan(before));
	});
});
