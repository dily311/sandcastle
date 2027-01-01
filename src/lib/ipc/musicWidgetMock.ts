import type { commands } from "$/lib/bindings";
type Actions = Pick<typeof commands, Extract<keyof typeof commands, `musicWidget${string}`>>;
export function createMusicWidgetMock(): Actions {
	let open = false;
	return {
		musicWidgetSetOpenV1: async next => (open = next),
		musicWidgetExchangeV1: async () => ({ open, request: null }),
		musicWidgetPollV1: async () => null,
		musicWidgetActionV1: async () => false,
	};
}
