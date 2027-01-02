import type { EventSwipeV1, GenerateActionInputV1_Deserialize as ActionInput, TaskRecordV1_Serialize as Task, commands } from "$/lib/bindings";
import type { Phase1MockContext } from "./phase1Mock";
import type { Phase2TaskBridge } from "./phase2Mock";

const now = () => Date.now().toString();
const next = (value: string) => (BigInt(value) + 1n).toString();
const swipesOf = (event: { body: string; metaJson: string }): string[] => {
	const { swipes } = JSON.parse(event.metaJson || "{}") as { swipes?: string[] };
	return swipes ?? [event.body];
};

/** Another try, more of a reply, or a draft: each streams a few words and then changes the story as the engine would. */
export function createActionMockHandlers(requireStoryReady: () => void, phase1: Phase1MockContext, bridge: Phase2TaskBridge): Pick<typeof commands, "generateActionV1" | "storyListSwipesV1"> {
	function run(task: Task, { action, storyId, modelOverride }: ActionInput) {
		const words = { regenerate: ["Another ", "try ", `#${bridge.nextSerial()}`], continue: ["and then ", "the rain ", "stopped."], ghostwrite: ["I nod ", "and step ", "inside."], utility_gen: ["done"] }[action.mode];
		const id = `act-attempt-${bridge.nextSerial()}`;
		const attempt: Task["attempts"][number] = { id, taskId: task.id, attemptNo: 1, status: "running", dispatchState: "may_have_dispatched", checkpointSeq: "0", checkpointText: null, startedAtMs: now(), finishedAtMs: null, error: null };
		Object.assign(task, { status: "running", version: next(task.version), activeAttemptId: id });
		task.attempts.push(attempt);
		bridge.changed(task);
		let said = "";
		const tick = () => {
			if (task.activeAttemptId !== id) return;
			const word = words.shift();
			if (word !== undefined) {
				said += word;
				attempt.checkpointSeq = next(attempt.checkpointSeq);
				bridge.emit({ kind: "progressUpdated", databaseId: bridge.snapshot.databaseId, progress: { taskId: task.id, attemptId: id, progressSeq: attempt.checkpointSeq, current: 1, total: null, cumulativeText: said, reasoning: "" } });
				bridge.timers.set(task.id, setTimeout(tick, 20));
				return;
			}
			const settledMicrousd = "0";
			if (action.mode === "regenerate" || action.mode === "continue") {
				const seq = action.targetEventSeq;
				const event = phase1.getEffectiveEvent(storyId, seq)!;
				const tries = swipesOf(event);
				if (action.mode === "regenerate") tries.push(said);
				const body = action.mode === "regenerate" ? said : `${event.body} ${said}`;
				phase1.updateInternalEventSwipe(storyId, seq, body, JSON.stringify({ ...JSON.parse(event.metaJson), swipes: tries, activeSwipeIndex: tries.length - 1, written: { model: modelOverride ?? "fake-v1", ms: 3100 } }));
				task.resultText = JSON.stringify(action.mode === "regenerate" ? { outcome: "swipeAppended", eventUid: event.uid, eventSeq: seq, swipeIndex: tries.length - 1, settledMicrousd } : { outcome: "continued", eventUid: event.uid, eventSeq: seq, appendedChars: said.length, settledMicrousd });
			} else task.resultText = JSON.stringify({ outcome: "draft", text: said, settledMicrousd });
			bridge.finish(task, "completed");
		};
		bridge.timers.set(task.id, setTimeout(tick, 20));
	}

	return {
		generateActionV1: async input => {
			requireStoryReady();
			const task: Task = { id: `mock-action-${bridge.nextSerial()}`, requestId: input.requestId, taskType: "generate_action_v1", scopeKey: `story:${input.storyId}:${input.channel}`, specVersion: 1, status: "pending", version: "1", activeAttemptId: null, hasUnresolvedEffect: false, resultText: null, error: null, attempts: [], createdAtMs: now(), updatedAtMs: now(), keepEligibility: null };
			bridge.registerRunner(input.requestId, t => run(t, input));
			bridge.snapshot.tasks.unshift(task);
			bridge.changed(task);
			bridge.schedule();
			return { task: structuredClone(task), deduplicated: false };
		},
		storyListSwipesV1: async (storyId, seq): Promise<EventSwipeV1[]> => {
			requireStoryReady();
			const event = phase1.getEffectiveEvent(storyId, seq);
			if (!event) return [];
			const active = (JSON.parse(event.metaJson || "{}") as { activeSwipeIndex?: number }).activeSwipeIndex ?? 0;
			return swipesOf(event).map((body, swipeIndex) => ({ swipeIndex, body, isActive: swipeIndex === active, createdAtMs: event.realAtMs }));
		},
	};
}
