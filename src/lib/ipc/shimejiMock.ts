import type { commands, ShimejiFriendV1_Serialize as Friend, ShimejiSettingsV1_Serialize as Settings, ShimejiSlotV1_Serialize as Slot, ShimejiMotionV1, ShimejiMenuSideV1 } from "$/lib/bindings";

const slot = (): Slot => ({ frames: [], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 });
const defaults = (characterId: string, at: number): Settings => ({
	enabled: false, characterId, scale: 1, clickThrough: false, alwaysOnTop: true, reducedMotion: false,
	placement: { monitorKey: "", relX: 1 - at * 0.2, relY: 1 },
	sprites: { still: null, fall: slot(), walkLeft: slot(), customActions: [], walk: slot(), sit: slot(), sleep: slot() },
});
type Actions = Pick<typeof commands, Extract<keyof typeof commands, `shimeji${string}`>>;
export function createShimejiMock(): Actions {
	const saved: Friend[] = [];
	let revision = 0, layoutSeq = 0, left = 720;
	let motion: ShimejiMotionV1 = "grounded";
	let menuSide: ShimejiMenuSideV1 | null = null;
	const widget = () => saved.find(f => f.settings.enabled)?.settings ?? saved[0]?.settings ?? defaults("", 0);
	function snapshot() {
		const size = 160 * (widget().scale ?? 1);
		const sprite = { left, top: 900 - size, width: size, height: size };
		const menu = menuSide ? { left: menuSide === "right" ? left + size : left - 212, top: 648, width: 212, height: 252 } : null;
		return {
			layout: { width: 1600, height: 900, sprite, menuSide, menu },
			physics: { motion, perched: false, layoutSeq },
		};
	}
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
			if (characterId && saved.some(f => f.settings.characterId === characterId)) throw { code: "SHIMEJI_DUPLICATE_FRIEND" };
			const at = [0,1,2,3].find(at => !saved.some(f => f.slot === at));
			if (at === undefined) throw { code: "SHIMEJI_FRIEND_LIMIT" };
			saved.push({ slot: at, settings: defaults(characterId, at) });
			return list();
		},
		shimejiFriendRemoveV1: async at => { get(at); saved.splice(saved.findIndex(f => f.slot === at), 1); revision++; return list(); },
		shimejiSettingsSetV1: async (at, next) => {
			const friend = get(at);
			if (next.characterId && next.characterId !== friend.settings.characterId && saved.some(f => f.slot !== at && f.settings.characterId === next.characterId)) throw { code: "SHIMEJI_DUPLICATE_FRIEND" };
			if (next.enabled && !next.sprites.still && ![next.sprites.walk, next.sprites.sit, next.sprites.sleep, next.sprites.walkLeft, next.sprites.fall, ...(next.sprites.customActions ?? []).map(a => a.slot)].some(p => p?.frames.length)) throw { code: "SHIMEJI_NO_VALID_ASSET" };
			friend.settings = { ...(structuredClone(next) as Settings), placement: friend.settings.placement };
			revision++;
			return list();
		},
		shimejiRecoverControlsV1: async at => { get(at).settings.clickThrough = false; return list(); },
		shimejiBringToPrimaryV1: async at => { get(at).settings.placement = { monitorKey: "", relX: 1, relY: 1 }; return list(); },
		shimejiImportAssetV1: unsupported, shimejiInspectBlobV1: unsupported, shimejiFriendAssetV1: unsupported,
		shimejiWidgetAssetV1: unsupported,
		shimejiWidgetStateV1: async () => {
			const { sprites, scale, reducedMotion } = widget();
			return { ...snapshot(), revision, menuSide, sprites: structuredClone(sprites), scale, reducedMotion, language: "ko", hasEnvelope: false, hidden: false };
		},
		shimejiWidgetActionV1: async action => {
			let turned = false;
			const settings = widget();
			const before = snapshot().layout;
			switch (action.kind) {
				case "dragStart": motion = "dragging"; break;
				case "drop":
				case "cancelDrag": motion = "grounded"; break;
				case "openMenu": menuSide = left < 800 ? "right" : "left"; break;
				case "closeMenu": menuSide = null; break;
				case "setScale": settings.scale = action.scale ?? 1; break;
				case "tick": {
					if (menuSide || motion === "dragging" || settings.reducedMotion || action.intent === "rest") break;
					const next = left + (action.intent === "left" ? -2 : 2);
					left = Math.max(0, Math.min(before.width - before.sprite.width, next));
					turned = left !== next;
					break;
				}
			}
			if (before.sprite.left !== left || before.menuSide !== menuSide || before.sprite.width !== snapshot().layout.sprite.width) layoutSeq++;
			return { ...snapshot(), handled: true, turned };
		},
	};
}
