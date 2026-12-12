// 고급 메모리가 실제로 기억을 쌓을 수 있는지 한눈에 보여 주는 준비 상태 (설정 > 메모리 맨 위 줄)

export interface MemoryReadinessInput {
	/** 임베딩 API 프로필 id (`memory.apiProfileId`) */
	embedApiId: string | null | undefined;
	/** 임베딩 모델 이름 (`memory.model`) */
	embedModel: string | null | undefined;
	/** 추출 API 프로필 id (`memoryGraph.apiProfileId`, 비우면 대화의 API) */
	extractApiId: string | null | undefined;
	/** 등록된 API 프로필 id 목록 */
	apiIds: readonly string[];
	/** 자동 추출 (`memoryGraph.autoExtract`) */
	autoExtract: boolean;
}

export interface MemoryReadiness {
	/** 임베딩 API가 있고 모델 이름이 채워짐 (백엔드 `memory::check_config`와 같은 조건 + 지워진 프로필 확인) */
	embed: boolean;
	/** 추출에 쓸 API가 있음: 고른 프로필이 남아 있거나, 비웠으면 대화에 쓸 API가 하나라도 있음 */
	extract: boolean;
	autoExtract: boolean;
}

export function memoryReadiness(i: MemoryReadinessInput): MemoryReadiness {
	const has = (id: string | null | undefined) => !!id && i.apiIds.includes(id);
	return {
		embed: has(i.embedApiId) && !!i.embedModel?.trim(),
		extract: i.extractApiId ? has(i.extractApiId) : i.apiIds.length > 0,
		autoExtract: i.autoExtract,
	};
}
