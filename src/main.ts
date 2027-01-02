import { installThemeStyles } from "./lib/design/themes/load";
import { isTauri } from "@tauri-apps/api/core";
import { mount, unmount } from "svelte";
import App from "./app/App.svelte";
import { appearanceReady, restoreForCurrentNamespace } from "./app/appearance.svelte";
import {
	createAppLinkController,
	createBrowserLinkController,
	registerRemoteController,
} from "./app/link.svelte";
import { watchEnvironment } from "./lib/design/tokens/environment";
import {
	consumeBrowserPairingHash,
	fetchBrowserBootstrap,
	fetchBrowserCsrf,
	isBrowserLinkDocument,
} from "./lib/ipc/remoteTransport";
import { createTauriTransport, type TaskTransport } from "./lib/ipc/transport";
import { setStorageNamespace } from "./lib/storageNamespace";
import BrowserLinkGate from "./pages/settings/BrowserLinkGate.svelte";

let activeTransport: TaskTransport | null = null;

function reportFrontendError(kind: string, message: string, stack?: string) {
	if (!activeTransport) return;
	void activeTransport.commands.diagReportFrontendErrorV1({ kind, message, stack: stack ?? null }).catch(() => {}); // Reporting failures must not trigger another rejection.
}

window.addEventListener("error", ev => {
	reportFrontendError("window.error", ev.message || "Unknown error", ev.error?.stack);
});

window.addEventListener("unhandledrejection", ev => {
	const reason = ev.reason;
	const msg = reason instanceof Error ? reason.message : String(reason);
	const stack = reason instanceof Error ? reason.stack : undefined;
	reportFrontendError("unhandledrejection", msg, stack);
});

installThemeStyles();
watchEnvironment();

/** The splash stays until the saved theme is on the page, so its look never flashes in late. */
async function reveal() {
	await appearanceReady();
	document.getElementById("boot-splash")?.remove();
}

async function createPreviewTransport() {
	const { createMockTransport } = await import("./lib/ipc/mockTransport");
	return createMockTransport();
}

async function boot() {
	const target = document.getElementById("app");
	if (!target) return;

	let mounted: Record<string, unknown> | null = null;
	const unmountCurrent = async () => {
		if (!mounted) return;
		const prev = mounted;
		mounted = null;
		await unmount(prev);
	};

	// Explicit remote browser mode detection MUST run BEFORE !isTauri() mock fallback.
	if (isBrowserLinkDocument()) {
		void restoreForCurrentNamespace();
		const initialHashPair = consumeBrowserPairingHash();
		let gateHashPair = initialHashPair;

		const browserLink = createBrowserLinkController({
			unmountCurrent,
			onTransportChange: next => {
				activeTransport = next;
			},
			mountApp: transport => {
				mounted = mount(App, { target, props: { transport } });
			},
			mountGate: disconnectedReason => {
				const hashPair = gateHashPair;
				gateHashPair = null;
				mounted = mount(BrowserLinkGate, {
					target,
					props: {
						initialHashPair: hashPair,
						disconnectedReason: disconnectedReason ?? null,
						onAuthenticated: async ({ bootstrap, csrfToken }) => {
							await browserLink.enterRemoteSession(bootstrap, csrfToken);
						},
					},
				});
			},
		});
		registerRemoteController(browserLink.controller);

		// If a fresh #p= pairing fragment was opened, go straight to the pairing gate.
		// Otherwise check if an existing __Host-sc_link session cookie is already valid.
		if (!initialHashPair) {
			try {
				const csrfToken = await fetchBrowserCsrf();
				const bootstrap = await fetchBrowserBootstrap();
				await browserLink.enterRemoteSession(bootstrap, csrfToken);
				await reveal();
				return;
			} catch {
				// Not authenticated yet; fall through to BrowserLinkGate.
			}
		}

		setStorageNamespace("");
		mounted = mount(BrowserLinkGate, {
			target,
			props: {
				initialHashPair: gateHashPair,
				onAuthenticated: async ({ bootstrap, csrfToken }) => {
					await browserLink.enterRemoteSession(bootstrap, csrfToken);
				},
			},
		});
		gateHashPair = null;
		await reveal();
		return;
	}

	setStorageNamespace("");
	void restoreForCurrentNamespace();
	const localTransport = isTauri() ? createTauriTransport() : await createPreviewTransport();
	activeTransport = localTransport;

	const appLink = createAppLinkController(localTransport, {
		unmountCurrent,
		onTransportChange: next => {
			activeTransport = next;
		},
		mountApp: transport => {
			mounted = mount(App, { target, props: { transport } });
		},
	});
	registerRemoteController(appLink);

	mounted = mount(App, { target, props: { transport: localTransport } });
	await reveal();
}

void boot();
