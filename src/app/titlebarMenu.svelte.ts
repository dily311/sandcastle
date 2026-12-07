import type { MenuItem } from "$shared/ui";

/**
 * 화면별 타이틀바 더보기(EllipsisVertical) 메뉴 항목 등록소.
 * CharacterPage 등 개별 화면이 모바일에서 타이틀바 바텀 시트에 자기 메뉴를 합칠 때 사용한다.
 */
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
