/** What a person collects. Files that decide how the app works are in the settings. */
export const kinds = ["image", "document", "user_script", "music"] as const;
export type Kind = (typeof kinds)[number];

/** Stays while the app is open, so coming back finds the same tab. */
let picked = $state<Kind>("image");
export const libraryTab = {
	get picked() {
		return picked;
	},
	set picked(kind: Kind) {
		picked = kind;
	},
};
/** The music of this device is what the library shows next. */
export function openMusicTab() {
	picked = "music";
}
