import type { commands, ShimejiFriendV1_Serialize as Friend, ShimejiSettingsV1_Serialize as Settings, ShimejiSlotV1_Serialize as Slot } from "$/lib/bindings";

const slot = (): Slot => ({ frames: [], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 });
const defaults = (characterId: string, at: number): Settings => ({
	enabled: false, characterId, scale: 1, clickThrough: false, alwaysOnTop: true, reducedMotion: false,
	placement: { monitorKey: "", relX: 1 - at * 0.2, relY: 1 },
	sprites: { still: null, walk: slot(), sit: slot(), sleep: slot() },
});
type Actions = Pick<typeof commands, Extract<keyof typeof commands, `shimeji${string}`>>;
export function createShimejiMock(): Actions {
	const saved: Friend[] = [];
	const list = () => structuredClone(saved.toSorted((a, b) => a.slot - b.slot));
	const get = (at: number) => {
		const friend = saved.find(f => f.slot === at);
		if (!friend) throw { code: "SHIMEJI_FRIEND_NOT_FOUND" };
		return friend;
	};
	const unsupported = async (): Promise<never> => { throw { code: "SHIMEJI_INVALID_ASSET" }; };
	return {
		shimejiEnvelopeOpenV1: async () => [],
		shimejiSettingsGetV1: async () => list(),
		shimejiFriendAddV1: async characterId => {
			if (saved.some(f => f.settings.characterId === characterId)) throw { code: "SHIMEJI_DUPLICATE_FRIEND" };
			const at = [0,1,2,3].find(at => !saved.some(f => f.slot === at));
			if (at === undefined) throw { code: "SHIMEJI_FRIEND_LIMIT" };
			saved.push({ slot: at, settings: defaults(characterId, at) });
			return list();
		},
		shimejiFriendRemoveV1: async at => { get(at); saved.splice(saved.findIndex(f => f.slot === at), 1); return list(); },
		shimejiSettingsSetV1: async (at, next) => {
			const friend = get(at);
			if (next.characterId !== friend.settings.characterId) {
				if (friend.settings.characterId || !next.characterId) throw { code: "SHIMEJI_CHARACTER" };
				if (saved.some(f => f.settings.characterId === next.characterId)) throw { code: "SHIMEJI_DUPLICATE_FRIEND" };
			}
			if (next.enabled && !next.characterId) throw { code: "SHIMEJI_CHARACTER" };
			if (next.enabled && !next.sprites.still && ![next.sprites.walk, next.sprites.sit, next.sprites.sleep].some(p => p.frames.length)) throw { code: "SHIMEJI_NO_VALID_ASSET" };
			friend.settings = { ...(structuredClone(next) as Settings), placement: friend.settings.placement };
			return list();
		},
		shimejiRecoverControlsV1: async at => { get(at).settings.clickThrough = false; return list(); },
		shimejiBringToPrimaryV1: async at => { get(at).settings.placement = { monitorKey: "", relX: 1, relY: 1 }; return list(); },
		shimejiImportAssetV1: unsupported, shimejiInspectBlobV1: unsupported, shimejiFriendAssetV1: unsupported,
		shimejiWidgetAssetV1: unsupported, shimejiWidgetStateV1: unsupported, shimejiWidgetActionV1: unsupported,
	};
}
