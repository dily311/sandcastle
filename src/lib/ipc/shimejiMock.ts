import type { commands, ShimejiSettingsV1_Serialize as Settings, ShimejiSlotV1_Serialize as Slot } from "$/lib/bindings";

const slot = (): Slot => ({ frames: [], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 });
type Actions = Pick<typeof commands, Extract<keyof typeof commands, `shimeji${string}`>>;
export function createShimejiMock(): Actions {
	let saved: Settings = {
		enabled: false, characterId: "", scale: 1, clickThrough: false, alwaysOnTop: true, reducedMotion: false,
		placement: { monitorKey: "", relX: 1, relY: 1 },
		sprites: { still: null, walk: slot(), sit: slot(), sleep: slot() },
	};
	const unsupported = async (): Promise<never> => { throw { code: "SHIMEJI_INVALID_ASSET" }; };
	return {
		shimejiEnvelopeOpenV1: async () => [],
		shimejiSettingsGetV1: async () => structuredClone(saved),
		shimejiSettingsSetV1: async next => structuredClone(saved = structuredClone(next) as Settings),
		shimejiRecoverControlsV1: async () => structuredClone(saved = { ...saved, clickThrough: false }),
		shimejiBringToPrimaryV1: async () => structuredClone(saved = { ...saved, placement: { monitorKey: "", relX: 1, relY: 1 } }),
		shimejiImportAssetV1: unsupported, shimejiInspectBlobV1: unsupported,
		shimejiWidgetAssetV1: unsupported, shimejiWidgetStateV1: unsupported, shimejiWidgetActionV1: unsupported,
	};
}
