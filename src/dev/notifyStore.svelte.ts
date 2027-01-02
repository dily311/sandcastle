import type {
	NotifyFocusInputV1_Deserialize,
	NotifyPermissionStatusV1,
	NotifyPreviewResultV1_Serialize,
	NotifySettingsV1_Deserialize,
	NotifySettingsV1_Serialize,
	NotifyTestInputV1_Deserialize,
} from "$/lib/bindings";
import type { TaskTransport } from "$/lib/ipc/transport";

function formatError(error: unknown): string {
	if (error && typeof error === "object" && "message" in error) {
		const code = "code" in error && typeof error.code === "string" ? error.code : null;
		const msg = String(error.message);
		return code ? `${code} · ${msg}` : msg;
	}
	return String(error);
}

export function createNotifyStore({ commands }: TaskTransport) {
	let settings = $state.raw<NotifySettingsV1_Serialize | null>(null);
	let permission = $state.raw<NotifyPermissionStatusV1 | null>(null);
	let lastPreview = $state.raw<NotifyPreviewResultV1_Serialize | null>(null);
	let busy = $state(false);
	let notice = $state("");
	let error = $state("");

	async function loadSettings(): Promise<NotifySettingsV1_Serialize | null> {
		busy = true;
		error = "";
		try {
			const loaded = await commands.notifyGetSettingsV1();
			settings = loaded;
			notice = "Loaded notification settings";
			return loaded;
		} catch (err) {
			error = formatError(err);
			return null;
		} finally {
			busy = false;
		}
	}

	async function saveSettings(input: NotifySettingsV1_Deserialize): Promise<NotifySettingsV1_Serialize | null> {
		busy = true;
		error = "";
		try {
			const saved = await commands.notifySetSettingsV1(input);
			settings = saved;
			notice = saved.disguiseMode ? "Saved settings (Disguise Mode ON)" : "Saved settings";
			return saved;
		} catch (err) {
			error = formatError(err);
			return null;
		} finally {
			busy = false;
		}
	}

	async function setFocus(input: NotifyFocusInputV1_Deserialize): Promise<void> {
		try {
			await commands.notifySetFocusV1(input);
		} catch (err) {
			error = formatError(err);
		}
	}

	async function requestPermission(): Promise<NotifyPermissionStatusV1 | null> {
		busy = true;
		error = "";
		try {
			const status = await commands.notifyRequestPermissionV1();
			permission = status;
			notice = status.granted
				? `Permission granted (${status.platform})`
				: `Permission denied (${status.platform})`;
			return status;
		} catch (err) {
			error = formatError(err);
			return null;
		} finally {
			busy = false;
		}
	}

	async function sendTest(input: NotifyTestInputV1_Deserialize): Promise<NotifyPreviewResultV1_Serialize | null> {
		busy = true;
		error = "";
		try {
			const result = await commands.notifySendTestV1(input);
			lastPreview = result;
			notice = result.dispatched
				? `Dispatched (${result.disguised ? "disguised" : "normal"}) on ${result.platform}`
				: `Preview only (notifications disabled) on ${result.platform}`;
			return result;
		} catch (err) {
			error = formatError(err);
			return null;
		} finally {
			busy = false;
		}
	}

	return {
		get settings() { return settings; },
		get permission() { return permission; },
		get lastPreview() { return lastPreview; },
		get busy() { return busy; },
		get notice() { return notice; },
		get error() { return error; },
		loadSettings,
		saveSettings,
		setFocus,
		requestPermission,
		sendTest,
	};
}

export type NotifyStore = ReturnType<typeof createNotifyStore>;
