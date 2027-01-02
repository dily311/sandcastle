import { t } from "$/i18n/index.svelte";
import type { Condition, GameMeta } from "../meta/gameMeta";

/** A small game to begin with: closeness that grows over three scenes and ends one of two ways. */
export function romance(): GameMeta {
	const love = t("game.romance.love");
	const days = t("game.romance.days");
	const at = (variable: string, op: Condition["op"], value: number): Condition => ({ variable, op, value });
	const scene = (id: "first" | "closer" | "answer", next: GameMeta["scenes"][number]["next"] = []) => ({ id, title: t(`game.romance.${id}`), brief: t(`game.romance.${id}Brief`), place: null, when: id === "first" ? [] : [at(love, ">=", id === "closer" ? 30 : 60)], next });
	return {
		variables: [
			{ key: love, type: "number", initial: "10", min: 0, max: 100, show: "status", visibility: "public" },
			{ key: days, type: "number", initial: "1", min: 1, max: 30, show: "status", visibility: "public" },
			{ key: t("game.romance.bag"), type: "list", initial: "[]", show: "bag", visibility: "private" },
		],
		scenes: [scene("first", [{ sceneId: "closer", when: [at(love, ">=", 30)] }]), scene("closer", [{ sceneId: "answer", when: [at(love, ">=", 60)] }]), scene("answer")],
		endings: [
			{ id: "together", title: t("game.romance.together"), when: [at(love, ">=", 90)], order: 0 },
			{ id: "apart", title: t("game.romance.apart"), when: [at(days, ">=", 30), at(love, "<=", 59)], order: 1 },
		],
		backgrounds: {},
		placeAliases: {},
		placeBgmCues: {},
	};
}
