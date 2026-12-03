// 메신저·대화방 창 (5-I, ADR-037): 어떤 창인가. 백엔드가 시작 스크립트로 `window.__SC_WINDOW__`를 넣고,
// 브라우저 미리보기에서는 `?w=messenger`·`?w=chat&conv=<id>`로 흉내 낸다.
export type WindowKind = { kind: "messenger" } | { kind: "chat"; conv: string };

export function windowKindOf(injected: unknown, search: string): WindowKind | null {
	const v = injected as { kind?: string; conv?: string | null } | undefined;
	const q = new URLSearchParams(search);
	const kind = v?.kind ?? q.get("w");
	const conv = v?.conv ?? q.get("conv");
	if (kind === "messenger") return { kind };
	if (kind === "chat" && conv) return { kind, conv };
	return null;
}

export function currentWindowKind(): WindowKind | null {
	return windowKindOf((window as unknown as { __SC_WINDOW__?: unknown }).__SC_WINDOW__, location.search);
}
