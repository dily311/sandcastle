import type {
	ContextUsage_Serialize,
	MacroMode,
	RegexPlacement,
	RegexScope,
	RegexScriptInput_Deserialize,
	RegexScript_Serialize,
	RegexTarget,
	StoryLocks,
	StorySettingsPatch_Deserialize,
	StorySettings_Serialize,
} from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";

export type {
	MacroMode as RegexMacroMode,
	RegexPlacement,
	RegexScope,
	RegexTarget,
	StoryLocks,
};

export type StorySettingsData = StorySettings_Serialize;
export type StorySettingsPatch = StorySettingsPatch_Deserialize;
export type ContextUsageData = ContextUsage_Serialize;
export type RegexScriptData = RegexScript_Serialize;
export type RegexScriptInputData = RegexScriptInput_Deserialize;

const pending = new Map<string, Promise<StorySettingsData>>();

export async function getStorySettings(story: string): Promise<StorySettingsData | null> {
	await pending.get(story)?.catch(() => {});
	return await call(commands.getStorySettings(story), {
		source: "chat",
		silent: true,
	});
}

export async function updateStorySettings(
	story: string,
	patch: StorySettingsPatch,
): Promise<StorySettingsData> {
	const previous = pending.get(story);
	const save = async () => {
		await previous?.catch(() => {});
		return call(commands.updateStorySettings(story, patch), { source: "chat" });
	};
	const request = save();
	pending.set(story, request);
	try {
		return await request;
	} finally {
		if (pending.get(story) === request) pending.delete(story);
	}
}

export async function getContextUsage(story: string): Promise<ContextUsageData | null> {
	return await call(commands.contextUsage(story), {
		source: "chat",
		silent: true,
	});
}

export async function listRegexScripts(scope?: RegexScope | null): Promise<RegexScriptData[]> {
	const result = await call(commands.listRegexScripts(scope ?? null), {
		source: "regex",
		silent: true,
	});
	return Array.isArray(result) ? result : [];
}

export async function upsertRegexScript(script: RegexScriptInputData): Promise<RegexScriptData> {
	return await call(commands.upsertRegexScript(script), {
		source: "regex",
	});
}

export async function deleteRegexScript(id: string): Promise<void> {
	await call(commands.deleteRegexScript(id), { source: "regex" });
}
