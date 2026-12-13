import type { MenuItem } from "$shared/ui";

class TitlebarMenuStore {
	private getter = $state<(() => MenuItem[]) | null>(null);

	get items(): MenuItem[] {
		return this.getter ? this.getter() : [];
	}

	register(getItems: () => MenuItem[]) {
		this.getter = getItems;
		return () => {
			if (this.getter === getItems) this.getter = null;
		};
	}
}

export const titlebarMenu = new TitlebarMenuStore();
