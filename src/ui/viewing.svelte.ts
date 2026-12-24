import type { IconName } from "./icons";

export interface Shown {
	sha256: string;
	name: string;
	/** What else can be done with it. */
	actions?: { label: string; icon: IconName; disabled?: boolean; run: () => void }[];
}
interface View {
	list: Shown[];
	at: number;
	/** While a picture is being picked. */
	onpick?: (picture: Shown) => void;
}
let view = $state.raw<View | null>(null);
/** The large view. There is one for the whole app. */
export const viewer = {
	get view() {
		return view;
	},
	show(list: Shown[], at = 0, onpick?: (picture: Shown) => void) {
		if (list[at]) view = { list, at, onpick };
	},
	step(by: number) {
		if (view) view = { ...view, at: (view.at + by + view.list.length) % view.list.length };
	},
	close: () => void (view = null),
};
