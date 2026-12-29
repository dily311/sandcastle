import type { LinkBootstrapV1 } from "$/lib/bindings";
import {
	createRemoteHttpTransport,
	createRemoteProxyTransport,
	logoutBrowser,
	makeIpcError,
	readStoredBrowserCsrf,
	writeStoredBrowserCsrf,
	type TauriEventListen,
} from "$/lib/ipc/remoteTransport";
import type { RemoteSessionInfo, TaskTransport } from "$/lib/ipc/transport";
import { setStorageNamespace, storageNamespaceForRemote } from "$/lib/storageNamespace";

export interface RemoteSessionController {
	connectAppHost: (hostId: string) => Promise<void>;
	disconnectRemote: () => Promise<void>;
}

let controller: RemoteSessionController | null = null;
let onAmbiguousHandler: (() => void) | null = null;

/** Registers the active root mount controller (installed by `src/main.ts` or tests). */
export function registerRemoteController(next: RemoteSessionController | null): void {
	controller = next;
}

/** Registers the currently mounted App's resync handler for ambiguous RPC recovery. */
export function registerAmbiguousResyncHandler(handler: (() => void) | null): void {
	onAmbiguousHandler = handler;
}

export function triggerAmbiguousResync(): void {
	onAmbiguousHandler?.();
}

export async function connectAppRemote(hostId: string): Promise<void> {
	if (!controller) {
		throw new Error("LINK_CONTROLLER_UNAVAILABLE");
	}
	await controller.connectAppHost(hostId);
}

export async function disconnectRemote(): Promise<void> {
	if (!controller) return;
	await controller.disconnectRemote();
}

/** Android 17 asks the person before the app may reach devices on the local network. */
export async function allowLocalNetwork(commands: { deviceLinkEnsureLocalNetworkPermissionV1: () => Promise<{ granted: boolean }> }): Promise<void> {
	const { granted } = await commands.deviceLinkEnsureLocalNetworkPermissionV1();
	if (!granted) throw makeIpcError("LINK_LOCAL_NETWORK_DENIED", "Local network access was not allowed");
}

export function bootstrapToRemoteInfo(hostId: string, bootstrap: LinkBootstrapV1): RemoteSessionInfo {
	return {
		mode: "app",
		hostId,
		storyDatabaseId: bootstrap.storyDatabaseId,
		hostDeviceId: bootstrap.hostDeviceId,
		hostName: bootstrap.hostName,
		role: bootstrap.role,
		peerKind: bootstrap.peerKind,
		restoreGeneration: bootstrap.restoreGeneration,
		visibilityEpoch: bootstrap.visibilityEpoch,
		viewPort: bootstrap.viewPort,
	};
}

export interface AppRootMountDriver {
	mountApp: (transport: TaskTransport) => void;
	unmountCurrent: () => Promise<void> | void;
	onTransportChange?: (transport: TaskTransport) => void;
	listenEvent?: TauriEventListen;
}

/**
 * Coordinates full Svelte App unmount/remount transitions between Local Mode
 * and App-to-App Remote Mode B, updating the `remote:<storyDatabaseId>:` storage
 * namespace BEFORE mounting the new App instance.
 */
export function createAppLinkController(localTransport: TaskTransport, driver: AppRootMountDriver): RemoteSessionController {
	let activeRemote: TaskTransport | null = null;
	let switching = false;

	async function connectAppHost(hostId: string): Promise<void> {
		if (switching) return;
		switching = true;
		try {
			await allowLocalNetwork(localTransport.commands);
			const bootstrap = await localTransport.commands.deviceLinkBootstrapHostV1(hostId);
			const connectionId = await localTransport.commands.deviceLinkConnectRemoteV1(hostId);
			const remoteInfo = bootstrapToRemoteInfo(hostId, bootstrap);

			await driver.unmountCurrent();
			setStorageNamespace(storageNamespaceForRemote(remoteInfo.storyDatabaseId));

			const remoteTransport = createRemoteProxyTransport(hostId, localTransport, {
				remoteInfo,
				connectionId,
				listenEvent: driver.listenEvent,
				onAmbiguousRpc: () => triggerAmbiguousResync(),
				onReconnect: () => triggerAmbiguousResync(),
			});
			activeRemote = remoteTransport;
			driver.onTransportChange?.(remoteTransport);
			driver.mountApp(remoteTransport);
		} catch (error) {
			await localTransport.commands.deviceLinkDisconnectRemoteV1().catch(() => {});
			throw error;
		} finally {
			switching = false;
		}
	}

	async function disconnectRemote(): Promise<void> {
		if (switching || !activeRemote) return;
		switching = true;
		try {
			const previous = activeRemote;
			activeRemote = null;
			await driver.unmountCurrent();
			previous.dispose?.();
			setStorageNamespace("");
			driver.onTransportChange?.(localTransport);
			driver.mountApp(localTransport);
		} finally {
			switching = false;
		}
	}

	return { connectAppHost, disconnectRemote };
}

export interface BrowserRootMountDriver {
	mountApp: (transport: TaskTransport) => void;
	mountGate: (disconnectedReason?: string | null) => void;
	unmountCurrent: () => Promise<void> | void;
	onTransportChange?: (transport: TaskTransport | null) => void;
	fetchImpl?: typeof fetch;
}

/**
 * Coordinates Browser Mode B transitions between the unauthenticated BrowserLinkGate
 * and the authenticated remote `<App>` with `remote:<storyDatabaseId>:` namespacing.
 */
export function createBrowserLinkController(driver: BrowserRootMountDriver) {
	let activeRemote: TaskTransport | null = null;
	let switching = false;
	let sessionCsrf: string | null = null;

	async function enterRemoteSession(bootstrap: RemoteSessionInfo, csrfToken: string): Promise<void> {
		if (switching) return;
		switching = true;
		try {
			sessionCsrf = csrfToken;
			await driver.unmountCurrent();
			setStorageNamespace(storageNamespaceForRemote(bootstrap.storyDatabaseId));
			const remoteTransport = createRemoteHttpTransport({
				remoteInfo: bootstrap,
				csrfToken,
				fetchImpl: driver.fetchImpl,
				onAmbiguousRpc: () => triggerAmbiguousResync(),
				onReconnect: () => triggerAmbiguousResync(),
				onUnauthorized: () => {
					void leaveToGate("unauthorized");
				},
			});
			activeRemote = remoteTransport;
			driver.onTransportChange?.(remoteTransport);
			driver.mountApp(remoteTransport);
		} finally {
			switching = false;
		}
	}

	async function leaveToGate(reason: string | null = "disconnected"): Promise<void> {
		if (switching) return;
		switching = true;
		try {
			const previous = activeRemote;
			activeRemote = null;
			await driver.unmountCurrent();
			previous?.dispose?.();
			writeStoredBrowserCsrf(null);
			sessionCsrf = null;
			setStorageNamespace("");
			driver.onTransportChange?.(null);
			driver.mountGate(reason);
		} finally {
			switching = false;
		}
	}

	const sessionController: RemoteSessionController = {
		connectAppHost: async () => {
			throw new Error("LINK_NATIVE_REQUIRED");
		},
		disconnectRemote: async () => {
			await logoutBrowser(sessionCsrf ?? readStoredBrowserCsrf(), driver.fetchImpl);
			sessionCsrf = null;
			await leaveToGate("disconnected");
		},
	};

	return {
		controller: sessionController,
		enterRemoteSession,
		leaveToGate,
	};
}
