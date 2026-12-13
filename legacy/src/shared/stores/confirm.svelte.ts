// 확인 창: const ok = await confirmAction({ title: "대화 삭제", message: "...", danger: true })
// 앱 셸의 <ConfirmHost />가 그린다.
export interface ConfirmActionOption {
	id: string;
	label: string;
	variant?: "primary" | "secondary" | "soft" | "ghost" | "danger";
}

export interface ConfirmRequest {
	title: string;
	message?: string;
	confirmLabel?: string;
	danger?: boolean;
	checkbox?: { label: string; checked?: boolean };
	/** 값을 입력받을 때 (이름 등). 있으면 입력값을 돌려준다 */
	input?: { value: string; placeholder?: string; allowEmpty?: boolean };
	/** 버튼 중 고르기 (슬래시 /buttons). 하나면 고른 이름, multiple이면 고른 이름들의 JSON 목록을 돌려준다 */
	choices?: string[];
	multiple?: boolean;
	/** 하단 동작 버튼 여러 개 (예: 덮어쓰기 / 새로 추가 / 취소). 누르면 `{ action, checked }`를 돌려준다 */
	actions?: ConfirmActionOption[];
	/** 취소 버튼 글 (없으면 "취소"). hideCancel이면 확인만 (/popup) */
	cancelLabel?: string;
	hideCancel?: boolean;
}

export interface ConfirmCheckboxResult {
	confirmed: true;
	checked: boolean;
}

export interface ConfirmActionResult {
	action: string;
	checked: boolean;
}

type ConfirmResult = string | boolean | ConfirmCheckboxResult | ConfirmActionResult | null;

interface Pending extends ConfirmRequest {
	resolve: (v: ConfirmResult) => void;
}

class ConfirmStore {
	current = $state<Pending | null>(null);

	ask(req: ConfirmRequest): Promise<ConfirmResult> {
		this.current?.resolve(null);
		return new Promise((resolve) => (this.current = { ...req, resolve }));
	}
	close(v: ConfirmResult) {
		const c = this.current;
		this.current = null;
		c?.resolve(v);
	}
}

export const confirmStore = new ConfirmStore();

/** 버튼 중 고르기. 취소하면 null */
export async function chooseFrom(req: Omit<ConfirmRequest, "input"> & { choices: string[] }): Promise<string | null> {
	const v = await confirmStore.ask(req);
	return typeof v === "string" ? v : null;
}

export async function confirmAction(req: Omit<ConfirmRequest, "input">): Promise<boolean> {
	return (await confirmStore.ask(req)) === true;
}

export async function confirmWithCheckbox(
	req: Omit<ConfirmRequest, "input" | "choices" | "multiple" | "actions"> & { checkbox?: ConfirmRequest["checkbox"] },
): Promise<{ confirmed: boolean; checked: boolean }> {
	const result = await confirmStore.ask(req);
	if (typeof result === "object" && result !== null && "confirmed" in result) return result;
	return { confirmed: result === true, checked: false };
}

/** 하단 버튼 여럿(+ 선택 체크박스) 중 하나를 고른다. 취소·닫기면 null */
export async function chooseAction(
	req: Omit<ConfirmRequest, "input" | "choices" | "multiple" | "confirmLabel" | "danger"> & { actions: ConfirmActionOption[] },
): Promise<ConfirmActionResult | null> {
	const result = await confirmStore.ask(req);
	if (typeof result === "object" && result !== null && "action" in result) return result;
	return null;
}

export async function promptText(req: ConfirmRequest & { input: NonNullable<ConfirmRequest["input"]> }): Promise<string | null> {
	const v = await confirmStore.ask(req);
	return typeof v === "string" ? v : null;
}
