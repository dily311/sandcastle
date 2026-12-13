import type { AvatarFit, Character_Serialize as Character } from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { castStore } from "$/features/character/castStore.svelte";
import type { CastCandidate, CastMember, CastMemberInput, CastSourceAction, RoomCast } from "./types";

export type { CastCandidate, CastMember, CastMemberInput, CastSourceAction, RoomCast };

const src = { source: "cast" };

export const isValidName = (name: string) => !!name.trim() && !/[|:：<>\n]/.test(name);

type Translate = (key: string, opts?: { values?: Record<string, string> }) => string;

export function castSummary(m: Pick<CastMember, "alwaysActive" | "keys" | "name" | "description">, $_: Translate): string {
	if (!m.description.trim()) return $_("cast.summaryNoDesc");
	if (m.alwaysActive) return $_("cast.summaryAlways");
	return m.keys.length ? m.keys.join(" · ") : $_("cast.summaryByName", { values: { name: m.name } });
}

export function castFit(v: string | null | undefined): AvatarFit | null {
	if (!v) return null;
	try {
		const f = JSON.parse(v) as AvatarFit;
		return typeof f === "object" && f ? f : null;
	} catch {
		return null;
	}
}

export function toInput(m: CastMember): CastMemberInput {
	return {
		id: m.id || null,
		characterId: m.characterId,
		conversationId: m.conversationId,
		name: m.name,
		description: m.description,
		avatar: m.avatar,
		avatarFit: m.avatarFit,
		color: m.color,
		status: m.status,
		alwaysActive: m.alwaysActive,
		keys: m.keys,
		aliases: m.aliases,
		enabled: m.enabled,
	};
}

export function invokeListCharacterCast(characterId: string): Promise<CastMember[]> {
	return commands.listCharacterCast(characterId);
}

export function invokeGetRoomCast(conversationId: string): Promise<RoomCast> {
	return commands.getRoomCast(conversationId);
}

export function invokeUpsertCastMember(input: CastMemberInput): Promise<CastMember> {
	return commands.upsertCastMember(input);
}

export function invokeDeleteCastMember(id: string): Promise<null> {
	return commands.deleteCastMember(id);
}

export function invokeCopyCastToCharacter(castMemberId: string): Promise<Character> {
	return commands.copyCastToCharacter(castMemberId);
}

export function invokeCopyCharacterToCast(characterId: string, ownerCharacterId: string): Promise<CastMember> {
	return commands.copyCharacterToCast(characterId, ownerCharacterId);
}

export function invokeSetRoomCastOff(conversationId: string, castMemberId: string, off: boolean): Promise<null> {
	return commands.setRoomCastOff(conversationId, castMemberId, off);
}

export function invokeListCastCandidates(
	characterId: string | null,
	conversationId: string | null,
): Promise<CastCandidate[]> {
	return commands.listCastCandidates(characterId, conversationId);
}

export function invokeImportCastFromLorebook(
	characterId: string | null,
	conversationId: string | null,
	entryIds: string[],
	source: CastSourceAction,
): Promise<CastMember[]> {
	return commands.importCastFromLorebook(characterId, conversationId, entryIds, source);
}

export function invokeGetPresence(story: string): Promise<string[]> {
	return commands.getPresence(story);
}

export function invokeSetPresence(story: string, people: string[]): Promise<null> {
	return commands.setPresence(story, people);
}

export const castEditor = {
	async save(m: CastMember): Promise<CastMember> {
		const r = await call(commands.upsertCastMember(toInput(m)), src);
		castStore.forget();
		return r;
	},
	async create(owner: { characterId?: string; conversationId?: string }, name: string): Promise<CastMember> {
		const r = await call(
			commands.upsertCastMember({
				name,
				characterId: owner.characterId ?? null,
				conversationId: owner.conversationId ?? null,
			}),
			src,
		);
		castStore.forget();
		return r;
	},
	async remove(id: string) {
		await call(commands.deleteCastMember(id), src);
		castStore.forget();
	},
};

export const castImportRequest = $state<{ characterId: string | null }>({ characterId: null });
