// 브라우저 개발용 가짜 캐릭터·대화 데이터와 커맨드 (실제 백엔드 동작을 흉내)
import type {
	ApiProfiles,
	Character_Serialize,
	ChatPhoneContact,
	ChatTurn_Serialize,
	ConversationFolder,
	Conversation_Serialize,
	Message_Serialize,
	Persona_Serialize,
	PromptPresets_Serialize,
	RegexScript_Serialize,
} from "../bindings";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
let seq = 100;
const uid = (p: string) => `${p}${seq++}`;
const MIN = 60_000;
const now = () => Date.now();

const character = (id: string, name: string, description: string, extra: Partial<Character_Serialize> = {}): Character_Serialize => ({
	id,
	name,
	avatar: null,
	cover: null,
	coverY: 50,
	avatarFit: null,
	profileImages: [],
	description,
	alternateDescriptions: [],
	firstMessage: null,
	alternateFirstMessage: [],
	exampleDialogue: null,
	systemPromptOverride: null,
	creatorNotes: null,
	worldInfoIds: [],
	color: null,
	tags: [],
	category: null,
	defaultPersonaId: null,
	defaultPromptPresetId: null,
	favorite: false,
	messageCount: 0,
	createdAt: now() - 90 * 24 * 60 * MIN,
	updatedAt: now(),
	...extra,
});

/** 캐릭터별 변수 정의 (미리보기 전용 메모리) */
const varDefs = new Map<string, unknown[]>();
/** 캐릭터별 상태창 틀 (미리보기 전용 메모리) */
const statusTemplates = new Map<string, string>();

const characters: Character_Serialize[] = [
	character("sera", "Seraphina", "엘도리아 숲의 수호자.\n숲 깊은 곳의 오두막에서 지친 여행자를 돌봄. 그림자 송곳니 무리로부터 숲을 지키는 오래된 마법의 주인.", {
		worldInfoIds: ["wb1"],
		tags: ["판타지", "힐러"],
		favorite: true,
		firstMessage: '*당신이 눈을 뜨자, 부드러운 빛 속에서 한 여인이 고개를 숙인다.*\n"눈을 떴군요. 다행이에요… 숲의 짐승들에게 쫓기다 쓰러졌었어요."',
		alternateFirstMessage: ['*오두막 문이 열리고 따뜻한 차 향이 번진다.* "깨어났군요."'],
		creatorNotes: '<h3>세라피나 v2</h3><p>숲 배경 판타지 롤플레이용.<br>첫 메시지 2개.</p>',
	}),
	character("aria", "Aria", "왕국 기사단 견습생. 서툴지만 성실함.", { tags: ["기사"] }),
	character("narr", "나레이터", "모든 이야기의 목소리."),
];

const personas: Persona_Serialize[] = [
	{ id: "default", name: "user", alias: null, avatar: null, description: "", worldInfoIds: [], tags: [], color: "", isSystemDefault: true, createdAt: 0, updatedAt: 0, avatarFit: null },
	{ id: "min", name: "Min", alias: null, avatar: null, description: "숲에서 길 잃은 여행자", worldInfoIds: [], tags: [], color: "", isSystemDefault: false, createdAt: 0, updatedAt: 0, avatarFit: null },
	{ id: "haru", name: "하루", alias: null, avatar: null, description: "대학생", worldInfoIds: [], tags: [], color: "", isSystemDefault: false, createdAt: 0, updatedAt: 0, avatarFit: null },
];

const presets: PromptPresets_Serialize[] = [
	{ id: "default", name: "기본 배치", description: null, presetType: "chat_completion", sourceFormat: "native", configJson: {}, settingsJson: null, compatibilityJson: null, createdAt: 0, updatedAt: 0 },
	{ id: "st", name: "Default (ST)", description: null, presetType: "chat_completion", sourceFormat: "sillytavern", configJson: {}, settingsJson: null, compatibilityJson: null, createdAt: 0, updatedAt: 0 },
	// 폰 SNS 기본 프리셋 (migration 126)
	{ id: "sns", name: "SNS", description: null, presetType: "chat_completion", sourceFormat: "native", configJson: {}, settingsJson: { temperature: 1, max_tokens: 16000, context_size: 32768, top_p: 0.95, stream: false }, compatibilityJson: null, createdAt: 0, updatedAt: 0 },
];

const apis: ApiProfiles[] = [{ id: "gemini", name: "Gemini", provider: "google", formatType: "google", baseUrl: "", model: "gemini-3.7-flash", customModels: [], verified: true, createdAt: 0, updatedAt: 0 }];

const folders: ConversationFolder[] = [{ id: "f1", characterId: "sera", name: "본편", sortOrder: 0, createdAt: 0, updatedAt: 0 }];

const regex: RegexScript_Serialize[] = [
	{
		id: "r1",
		name: "별표 지우기",
		findRegex: "/\\*/g",
		replaceString: "",
		trimStrings: [],
		placement: ["ai_output"] as never,
		target: "display" as never,
		scope: "global",
		scopeId: null,
		substituteMacros: "none" as never,
		runOnEdit: false,
		minDepth: null,
		maxDepth: null,
		enabled: false,
		sortOrder: 0,
		sourceFormat: "native",
		extraJson: null,
		createdAt: 0,
		updatedAt: 0,
	},
	// 캐릭터 전용 (설정 > 정규식에서 캐릭터별로 접혀 보이는지 확인용)
	...["상태창 숨기기", "생각 태그 지우기", "따옴표 정리"].map((name, i) => ({
		id: `rc${i}`,
		name,
		findRegex: "/<status>[\s\S]*?<\/status>/g",
		replaceString: "",
		trimStrings: [],
		placement: ["ai_output"] as never,
		target: "display" as never,
		scope: "character" as const,
		scopeId: "sera",
		substituteMacros: "none" as never,
		runOnEdit: false,
		minDepth: null,
		maxDepth: null,
		enabled: i !== 2,
		sortOrder: i + 1,
		sourceFormat: "sillytavern",
		extraJson: null,
		createdAt: 0,
		updatedAt: 0,
	})),
];

type Conv = Omit<Conversation_Serialize, "messageCount" | "lastMessageAt">;
const convs: Conv[] = [];
const chatPhoneChars: ChatPhoneContact[] = [];
/** 대화방 폰의 출연진 연락처 찾기 (출연진 데이터는 settings.ts에 있어 그쪽이 채운다) */
export const castLookup = { find: (_id: string): { id: string; name: string } | undefined => undefined };
const messages: Message_Serialize[] = [];
let pluginSetting = {
	translate: { apiProfileId: null as string | null, targetLang: "", inputLang: "English", autoTranslate: false },
	tts: { apiProfileId: null as string | null, model: "tts-1", voice: "alloy", speed: 1, autoRead: false, dialogueOnly: false },
	imageGen: {
		apiProfileId: null as string | null,
		model: "nai-diffusion-4-5-full",
		size: "832x1216",
		stylePrompt: "masterpiece, best quality",
		aiPrompt: true,
		promptApiProfileId: null as string | null,
		negativePrompt: "lowres, bad anatomy",
		steps: 28,
		scale: 5,
		sampler: "k_euler_ancestral",
		quality: "standard",
		autoGenerate: false,
	},
	quickReply: { sets: [] as unknown[] },
	phone: { apiProfileId: null as string | null, presetId: null as string | null, proactive: true, proactiveBackground: false },
	memory: { mode: "simple" as "simple" | "advanced", apiProfileId: null as string | null, model: "", dimensions: null as number | null, tokenCap: 200000, docPrefix: "", queryPrefix: "", autoRecall: false, recallTokens: 1500, recallTopK: 4, recallScope: "character", summaryLanguage: "", summarySendCharacter: false, summarySendPersona: false, summarySendWorldInfo: false, profileUpdate: false, profileReplace: false, aiNotes: false, autoChapters: false, relationSnapshots: false, summaryOutputTokens: 3000 },
	summary: { apiProfileId: null as string | null },
	memoryGraph: {
		apiProfileId: null as string | null,
		model: "",
		confirmTail: 4,
		localSimpleMode: false,
		autoExtract: false,
		summaryEvery: 10,
		recallQuotes: "important" as "off" | "important" | "all",
		keepRawMessages: 8,
		stateSnapshot: false,
		thresholds: {
			absFloor: null as number | null,
			localReinforceMin: null as number | null,
			relatedMin: null as number | null,
			tombstoneBlockMin: null as number | null,
		},
		embeddingMode: "remoteApi",
		localEmbed: {
			enabled: false,
			modelId: "embeddinggemma-300m-q4",
			dimensions: 256,
			acceptedTerms: false,
			modelPath: null as string | null,
		},
	},
	rewrite: { enabled: false, maxAttempts: 1, banned: true, bannedWords: [] as string[], stuck: true },
	ghost: { apiProfileId: null as string | null, length: "medium", guide: "", sendWithoutDraft: false },
	lint: { unclosed: "fix", repeat: "fix", stuck: "fix", impersonate: "fix", banned: "off", bannedWords: [] as string[], length: "off", minChars: 0, maxChars: 0, straightQuotes: false, normalizeEllipsis: false, normalizeMarkdown: false, trimEmphasisSpaces: false, normalizeWhitespace: false, reasoning: "off" },
	status: { aiVars: false },
	schedule: { aiEdit: false, aiAppointments: false, genMaxTokens: 20000 },
	sns: { feedCount: 10, drawAll: false, presetId: null as string | null, apiProfileId: null as string | null, model: "" },
	prompts: {},
	sync: { folder: null as string | null, auto: false, intervalMinutes: 30, target: "folder", driveEmail: null as string | null, wifiOnly: true },
};
// 공용 번역 캐시 (언어 + 원문 → 번역문)
const translationCache = new Map<string, string>();
// 이미지 갤러리 (브라우저 개발 모드: 자리 표시 그림)
type MockImage = {
	path: string;
	prompt: string;
	model: string;
	source: string;
	messageId: string | null;
	conversationId: string | null;
	createdAt: number;
	meta: { key: string; value: string }[];
	album: string | null;
	name: string | null;
	tags: string[];
	readonly: boolean;
};
const img = (p: Partial<MockImage> & { path: string }): MockImage => ({ prompt: "", model: "", source: "manual", messageId: null, conversationId: null, createdAt: Date.now(), meta: [], album: null, name: null, tags: [], readonly: false, ...p });
const gallery: MockImage[] = [
	img({
		path: "https://placehold.co/832x1216/png?text=forest",
		prompt: "1girl, silver hair, forest, night, moonlight",
		model: "nai-diffusion-4-5-full",
		createdAt: Date.now() - 3600_000,
		meta: [
			{ key: "크기", value: "832x1216" },
			{ key: "네거티브", value: "lowres, bad anatomy" },
			{ key: "단계", value: "28" },
			{ key: "프롬프트 반영", value: "5" },
			{ key: "샘플러", value: "k_euler_ancestral" },
		],
		tags: ["preset"],
	}),
	img({ path: "https://placehold.co/600x400/png?text=upload", source: "upload", name: "my_scene.png", tags: ["upload"], createdAt: Date.now() - 7200_000 }),
	// 이모티콘 팩 (5-K-3)
	img({ path: "https://placehold.co/160x160/png?text=hi", source: "upload", name: "안녕.png", tags: ["upload", "sticker:토끼"] }),
	img({ path: "https://placehold.co/160x160/png?text=lol", source: "upload", name: "웃음.png", tags: ["upload", "sticker:토끼"] }),
];
/** 갤러리 밖 그림 (캐릭터 에셋 등) */
const externalImages: MockImage[] = [img({ path: "https://placehold.co/400x400/png?text=cg", source: "asset", name: "Seraphina · smile", readonly: true, createdAt: Date.now() - 86_400_000 })];

function addConv(c: Partial<Conv> & { title: string; characterId: string }, ago: number): Conv {
	const t = now() - ago * MIN;
	const conv: Conv = {
		id: uid("c"),
		personaId: "min",
		worldInfoIds: [],
		mode: "chat",
		meta: null,
		pinned: false,
		readMode: false,
		imagesEnabled: true,
		createdAt: t,
		updatedAt: t,
		folderId: null,
		promptPresetId: null,
		apiProfileId: null,
		model: null,
		...c,
		hostConversationId: c.hostConversationId ?? null,
	};
	convs.push(conv);
	return conv;
}
function addMsg(conv: Conv, role: "user" | "assistant", content: string, ago: number, meta: Record<string, unknown> = {}) {
	const ch = characters.find((c) => c.id === conv.characterId);
	const t = now() - ago * MIN;
	const m: Message_Serialize = {
		id: uid("m"),
		conversationId: conv.id,
		seq: messages.filter((x) => x.conversationId === conv.id).length + 1,
		role,
		name: role === "assistant" ? (ch?.name ?? null) : (personas.find((p) => p.id === conv.personaId)?.name ?? "user"),
		content,
		characterId: role === "assistant" ? conv.characterId : null,
		meta: (role === "assistant" ? { info: { model: "gemini-3.7-flash" }, ...meta } : meta) as Message_Serialize["meta"],
		createdAt: t,
		updatedAt: t,
	};
	messages.push(m);
	return m;
}

{
	const a = addConv({ title: "숲에서 깨어남", characterId: "sera", pinned: true, folderId: "f1" }, 2);
	addMsg(a, "assistant", '*당신이 눈을 뜨자, 부드러운 빛 속에서 한 여인이 고개를 숙인다.*\n\n"눈을 떴군요. 다행이에요… 숲의 짐승들에게 쫓기다 쓰러졌었어요."', 42, { chapter: "숲에서 깨어남" });
	addMsg(a, "user", "여기가 어디죠? 숲인가요?", 41);
	// 응답 길이 한도에서 잘린 답 (5-E-20-6-6 표시 확인용)
	addMsg(a, "assistant", '"제 오두막이에요. 이 숲, 엘도리아는 제가 지키는 곳이에요. 여기선 아무도 당신을 해치지 못해요."\n*그녀가 따뜻한 차를 건넨', 40, { info: { model: "gemini-3.7-flash", finishReason: "MAX_TOKENS" } });
	// HTML 코드 블록 미리보기 확인용 (iframe으로 그려지고 JS가 돈다)
	addMsg(a, "assistant", ["그녀가 낡은 지도를 펼친다.", "```html", `<div style="padding:12px;border-radius:12px;background:#1f3b2d;color:#e8f5e9;font-family:system-ui"><b>엘도리아 숲 지도</b><p id="t">불러오는 중…</p><button onclick="document.getElementById('t').textContent='오두막 → 샘터 15분'">길 찾기</button></div>`, `<script>document.getElementById("t").textContent = "JS 실행됨";</script>`, "```", '"여기가 우리가 있는 곳이에요."'].join("\n"), 35);
	addMsg(a, "assistant", "(작가 메모: 다음 장면에서 늑대 무리 등장)", 30, { hidden: true, chapter: "그림자 송곳니" });
	addMsg(a, "assistant", "*멀리서 늑대 울음소리가 들린다. 세라피나의 표정이 굳는다.*", 2, {
		swipeId: 1,
		swipes: [
			{ content: "*창밖으로 바람이 분다.*", meta: {} },
			{ content: "*멀리서 늑대 울음소리가 들린다. 세라피나의 표정이 굳는다.*", meta: {} },
		],
	});
	const b = addConv({ title: "Branch #1", characterId: "sera", folderId: "f1" }, 300);
	addMsg(b, "user", "안녕", 300);
	const f = addConv({ title: "늑대 무리 습격", characterId: "sera", meta: { sillytavern: {} } }, 4000);
	// 변수 흐름 통계(M58) 확인용: AI가 바꾼 변수
	const hpFlow = [[{ key: "체력", from: "100", to: "80" }, { key: "기분", from: null, to: "긴장" }], null, [{ key: "체력", from: "80", to: "45" }], null, [{ key: "체력", from: "45", to: "70" }, { key: "기분", from: "긴장", to: "안도" }], null];
	for (let i = 0; i < 6; i++) addMsg(f, i % 2 ? "user" : "assistant", `${i + 1}번째 메시지`, 4000 - i, hpFlow[i] ? { varChanges: hpFlow[i] } : {});
	// 다인봇 감정 말머리 (5-F-2-4 확인용)
	addMsg(b, "assistant", "유나|smile: 안녕하세요! 저는 견습 마법사예요.\n유나|cry: 그런데 길을 잃었어요…\nSeraphina: 걱정 마요, 데려다줄게요.", 299);
	const c = addConv({ title: "성 앞의 약속", characterId: "aria" }, 1500);
	addMsg(c, "assistant", '"기사가 되면 꼭 지켜줄게. 도착하면 문자할게."', 1500, { info: { model: "gemini-3.7-flash" } });
	// 폰 대화 (Min의 폰)
	const p = addConv({ title: "Seraphina", characterId: "sera", mode: "phone" }, 8);
	addMsg(p, "assistant", "눈 떴어요?\n어제 숲에서 쓰러져 있길래 데려왔어요", 10);
	addMsg(p, "user", "여기 어디예요??", 9);
	addMsg(p, "assistant", "제 오두막이에요\n조금 더 쉬어요\n일어나면 거실로 나와요", 8, { info: { model: "gemini-3.7-flash" } });
	// 폰 생활감 (5-A-5): 반응이 붙은 내 말, 30초 뒤 읽고 90초 뒤 오는 답
	addMsg(p, "user", "고마워요 ㅠㅠ", 3, { reaction: "❤️", reactionAt: now() - 2 * MIN });
	addMsg(p, "user", "지금 뭐 해요?", 1);
	addMsg(p, "assistant", "약초 손질 중이에요\n이따 얘기해요", 1, { info: { model: "gemini-3.7-flash", readAt: now() + 30_000, deliverAt: now() + 90_000 } });
}

// 큰 데이터 확인용 (1-K-3, Q7): 주소에 ?many 를 붙이면 캐릭터·대화를 1500개씩 더한다 (미리보기 전용)
// (?many=chars 또는 ?many=convs 면 그쪽만)
const many = typeof location !== "undefined" ? new URLSearchParams(location.search).get("many") : null;
if (many !== null) {
	for (let i = 0; i < 1500; i++) {
		if (many !== "convs") characters.push(character(`many${i}`, `테스트 캐릭터 ${i}`, `많은 데이터 확인용 ${i}`, { tags: [i % 2 ? "짝" : "홀"] }));
		if (many !== "chars") addConv({ title: `세라 대화 ${i}`, characterId: "sera" }, 3000 + i);
	}
}

const view = (c: Conv): Conversation_Serialize => {
	const mine = messages.filter((m) => m.conversationId === c.id);
	return { ...c, messageCount: mine.length, lastMessageAt: mine.length ? Math.max(...mine.map((m) => m.createdAt)) : null };
};
const conv = (id: string) => {
	const c = convs.find((c) => c.id === id);
	if (!c) throw { code: "RESOURCE_NOT_FOUND", category: "NOT_FOUND", message: "대화를 찾을 수 없음", retryable: false };
	return c;
};
const msgsOf = (id: string) => messages.filter((m) => m.conversationId === id).sort((a, b) => a.createdAt - b.createdAt);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const running = new Map<string, { cancelled: boolean }>();
const REPLIES = [
	'*세라피나가 창밖을 살피며 낮게 속삭인다.* "조용히 해요. 저 소리… 그림자 송곳니예요."',
	'"걱정 말아요." *그녀가 지팡이를 쥔다.* "이 오두막엔 결계가 있어요. 하지만 오래 버티진 못해요."',
	'*희미한 빛이 그녀의 손끝에 모인다.* "같이 가요. 혼자 두지 않을게요."',
];

// 빠른 답장 세트 (5-E-20-5-4, DB quick_reply_sets 흉내): 전역 하나(버튼 여럿), Seraphina 전용 하나
const QUICK = '/input 빠르게 지시할 내용은? | /setvar key=user_topic {{pipe}} ||\n/if left={{getvar::user_topic}} right="" rule=eq {: /echo "생성을 취소하였습니다." | /abort :} ||\n/gen 프롬프트 내용 : {{getvar::user_topic}} | /sendas name="{{char}}"';
const qrItem = (id: string, label: string, message: string) => ({ id, label, message, hidden: false });
let quickReplySets = [
	{ id: "qr1", name: "지시", scope: "global", scopeId: null as string | null, enabled: true, autoSend: false, sortOrder: 0, createdAt: 0, updatedAt: 0, items: [qrItem("q1", "빠른 지시", QUICK), qrItem("q2", "인사", "안녕, 오늘은 어때?"), ...["주변 묘사", "시간 넘기기", "속마음", "회상", "요약", "날씨", "다음 장면", "분위기 바꾸기"].map((l, i) => qrItem(`q${i + 3}`, l, `/gen ${l}를 한 문단으로 | /sendas name="{{char}}"`))] },
	{ id: "qr2", name: "세라피나 전용", scope: "character", scopeId: "sera" as string | null, enabled: true, autoSend: true, sortOrder: 1, createdAt: 0, updatedAt: 0, items: [qrItem("s1", "치유 마법", "*세라피나가 손을 뻗어 치유 마법을 건다*")] },
];

/** 슬래시 스크립트가 남긴 보낸 프롬프트 (5-E-20-6-10) */
const mockPrompts: Record<string, unknown> = {};
const failedOnce = new Set<string>();

const PHONE_REPLIES = ["눈 떴어요?\n어제 숲에서 쓰러져 있길래 데려왔어요", "괜찮아요 ㅎㅎ\n천천히 쉬어요", "지금 오두막이에요\n올 때 빵 좀 사다 줄래요?"];

function memberName(m: { kind: string; id: string }) {
	return m.kind === "cast" ? (castLookup.find(m.id)?.name ?? "?") : (characters.find((x) => x.id === m.id)?.name ?? personas.find((x) => x.id === m.id)?.name ?? "?");
}
/** 단체 채팅방이면 멤버 이름 */
function groupNames(c: Conv | undefined): string[] | null {
	const p = (c?.meta as { phone?: { contact?: { kind?: string }; group?: { members?: { kind: string; id: string }[] } } } | null)?.phone;
	return p?.contact?.kind === "group" ? (p.group?.members ?? []).map(memberName) : null;
}

async function generate(convId: string, onEvent: { onmessage: (m: { chunk: string }) => void }) {
	if (running.has(convId)) throw { code: "INVALID_INPUT", category: "VALIDATION", message: "이미 응답을 만드는 중", retryable: false };
	const state = { cancelled: false };
	running.set(convId, state);
	const c = convs.find((c) => c.id === convId);
	// 단체 채팅방 (M68): 멤버들이 `이름: 메시지` 줄로
	const names = groupNames(c);
	const pool = names
		? [`${names[0]}: 다들 모였네?\n${names[1] ?? names[0]}: 응 나 왔어\n${names[0]}: ㅋㅋ 반가워`]
		: c?.mode === "phone"
			? PHONE_REPLIES
			: REPLIES;
	const text = pool[Math.floor(Math.random() * pool.length)];
	let out = "";
	try {
		await sleep(400);
		onEvent.onmessage({ chunk: "" }); // 엔진처럼 생성 시작 신호
		await sleep(600);
		// localStorage.mockChunk = "big" 이면 Gemini처럼 큰 덩어리 몇 개로 보낸다 (화면의 나눠 보이기 확인용)
		const big = (() => {
			try {
				return localStorage.getItem("mockChunk") === "big";
			} catch {
				return false;
			}
		})();
		for (const piece of big ? (text.repeat(4).match(/.{1,200}/gsu) ?? []) : (text.match(/.{1,3}/gsu) ?? [])) {
			if (state.cancelled) break;
			out += piece;
			onEvent.onmessage({ chunk: piece });
			await sleep(35);
		}
	} finally {
		running.delete(convId);
	}
	if (state.cancelled && !out.trim()) throw { code: "AI_REQUEST_CANCELLED", category: "AI_PROVIDER", message: "AI 요청이 취소되었습니다", retryable: false };
	return { content: out, info: { model: "gemini-3.7-flash", apiProfileId: "gemini", genStarted: now(), genFinished: now(), cancelled: state.cancelled } };
}

export const chatHandlers: Record<string, (a: Args) => unknown> = {
	// ---- 코어 플러그인 AI 도구 (흉내만) ----
	ghostwrite: ({ brief }) => (brief ? `${String(brief)} — 그래, 그렇게 하자.` : "응, 좋아. 다음엔 어떻게 할까?"),
	ghostwrite_cancel: () => false,
	revert_lint: () => null,
	get_conversation_summary: () => ({ text: "- 숲에서 열쇠를 찾음\n- 약속을 함", coveredCount: 12, rev: 2, editedByUser: false, hasPrev: true, tokens: 24, updatedAt: Date.now(), failure: null }),
	set_conversation_summary: ({ text }) => ({ text, coveredCount: 12, rev: 3, editedByUser: true, hasPrev: true, tokens: 10, updatedAt: Date.now(), failure: null }),
	clear_conversation_summary: () => null,
	undo_conversation_summary: () => null,
	summarize_conversation_now: () => ({ text: "- 새 요약", coveredCount: 20, rev: 4, editedByUser: false, hasPrev: true, tokens: 8, updatedAt: Date.now(), failure: null }),
	get_memory_status: () => ({ chunksCurrent: 12, chunksOther: 0, vectors: 12, fileBytes: 262144 }),
	// AI 메모 (M49): 미리보기용 고정 목록
	list_ai_notes: () => aiNotesView(),
	edit_ai_note: () => aiNotesView(),
	add_ai_note: () => aiNotesView(),
	pin_ai_note: () => aiNotesView(),
	move_ai_note: () => aiNotesView(),
	preview_memory_index: () => ({ conversations: 3, chunks: 12, cached: 4, toEmbed: 8, estTokens: 9600, tokenCap: 200000, overCap: false }),
	run_memory_index: () => ({ conversations: 3, chunks: 12, embedded: 8, cached: 4, tokens: 9600 }),
	search_memory: ({ request }) => ({
		hits: [
			{ conversationId: "mock", conversationTitle: "예시 대화", firstMessageId: "m1", lastMessageId: "m3", score: 0.81, snippet: `사용자: ${(request as { query: string }).query} 이야기
AI: 그때 이야기를 다시 해 볼까요?`, stale: false },
			{ conversationId: "mock", conversationTitle: "예시 대화", firstMessageId: "m9", lastMessageId: "m11", score: 0.42, snippet: "AI: 비슷한 장면이 있었어요.", stale: true },
		],
		scanned: 12,
		truncated: false,
		otherModelChunks: 0,
	}),
	purge_memory: () => 0,
	get_plugin_setting: () => pluginSetting,
	update_plugin_setting: ({ setting }) => (pluginSetting = setting as typeof pluginSetting),
	translate_text: ({ text, to }) => {
		const fallbackLang = (typeof localStorage !== "undefined" && localStorage.getItem("sc.locale") === "ko") ? "한국어" : "English";
		const lang = (to as string) || pluginSetting.translate.targetLang || fallbackLang;
		const out = `[${lang}] ${text}`;
		translationCache.set(`${lang}\u0000${text}`, out);
		return out;
	},
	get_cached_translations: ({ texts, to }) => {
		const fallbackLang = (typeof localStorage !== "undefined" && localStorage.getItem("sc.locale") === "ko") ? "한국어" : "English";
		const lang = (to as string) || pluginSetting.translate.targetLang || fallbackLang;
		return (texts as string[]).map((t) => translationCache.get(`${lang}\u0000${t}`) ?? null);
	},
	translate_message: ({ messageId }) => {
		const m = messages.find((x) => x.id === messageId)!;
		const fallbackLang = (typeof localStorage !== "undefined" && localStorage.getItem("sc.locale") === "ko") ? "한국어" : "English";
		const lang = pluginSetting.translate.targetLang || fallbackLang;
		m.meta = { ...((m.meta as object) ?? {}), translation: { lang, text: `[${lang}] ${m.content}`, source: m.content } } as never;
		return m;
	},
	speak_text: () => "C:/mock/tts.mp3",
	list_tts_voices: () => [
		{ id: "21m00Tcm4TlvDq8ikWAM", name: "Rachel", description: "female, calm" },
		{ id: "AZnzlk1XvdvUeBnXmlld", name: "Domi", description: "female, strong" },
	],
	list_generated_images: () => gallery,
	list_all_images: () => [...gallery, ...externalImages],
	set_image_tags: ({ path, tags }) => {
		const g = gallery.find((x) => x.path === path)!;
		g.tags = tags as string[];
		return g;
	},
	// 이모티콘 뜻 (5-L-1)
	set_image_description: ({ path, description }) => {
		const g = gallery.find((x) => x.path === path)! as MockImage & { description?: string | null };
		g.description = (description as string).trim() || null;
		return g;
	},
	// 그림 가져오기: 미리보기에는 파일이 없어 이름만 쓴 자리 그림
	import_gallery_images: ({ paths }) =>
		(paths as string[]).map((p) => {
			const name = p.split(/[\/]/).pop() ?? "img.png";
			const g = img({ path: `https://placehold.co/160x160/png?text=${encodeURIComponent(name)}`, source: "upload", name, tags: ["upload"] });
			gallery.push(g);
			return g;
		}),
	rename_gallery_image: ({ path, name }) => {
		const g = gallery.find((x) => x.path === path)!;
		g.name = name as string;
		return g;
	},
	delete_gallery_images: ({ paths }) => {
		let n = 0;
		for (const p of paths as string[]) {
			const i = gallery.findIndex((g) => g.path === p);
			if (i >= 0) {
				gallery.splice(i, 1);
				n++;
			}
		}
		return n;
	},
	delete_generated_image: ({ path }) => {
		const i = gallery.findIndex((g) => g.path === path);
		if (i >= 0) gallery.splice(i, 1);
		return null;
	},
	generate_image_from_prompt: ({ prompt, source }) => {
		const made = img({ path: `https://placehold.co/832x1216/png?text=${encodeURIComponent(String(prompt).slice(0, 16))}`, prompt: `${prompt}, ${pluginSetting.imageGen.stylePrompt}`, model: pluginSetting.imageGen.model, source: (source as string) ?? "manual" });
		gallery.unshift(made);
		return made;
	},
	generate_message_image: ({ messageId }) => {
		const m = messages.find((x) => x.id === messageId)!;
		const list = ((m.meta as { generatedImages?: unknown[] } | null)?.generatedImages ?? []) as unknown[];
		m.meta = { ...((m.meta as object) ?? {}), generatedImages: [...list, { path: "https://placehold.co/512x320/png?text=scene", prompt: "a forest cabin at dawn", createdAt: Date.now() }] } as never;
		return m;
	},
	get_all_characters: () => characters,
	get_all_conversations: () => convs.map(view).sort((a, b) => b.updatedAt - a.updatedAt),
	get_conversation: ({ id }) => view(conv(id)),
	get_all_personas: () => personas,
	list_prompt_presets: () => presets,
	get_all_api_profile: () => apis,
	get_conv_settings: () => ({ defaultPersonaId: "min" }),
	list_regex_scripts: () => regex,
	upsert_regex_script: ({ input }) => {
		const i = regex.findIndex((r) => r.id === input.id);
		if (i < 0) {
			const r = { ...input, id: uid("r"), sourceFormat: input.sourceFormat ?? "native", createdAt: now(), updatedAt: now() };
			regex.push(r);
			return r;
		}
		regex[i] = { ...regex[i], ...input, updatedAt: now() };
		return regex[i];
	},
	// 출연진 에셋 확인용 (M47-4): Seraphina 에셋 중 `유나_감정`은 출연진 유나의 그림
	list_character_images: ({ characterId }) =>
		characterId !== "sera"
			? []
			: ["joy", "유나_smile", "유나-cry", "유나"].map((key, i) => ({
					id: `img${i}`,
					characterId: "sera",
					key,
					path: `https://placehold.co/96x96/png?text=${encodeURIComponent(key)}`,
					thumbnailPath: null,
					enabled: true,
					sortOrder: i,
					createdAt: i,
					updatedAt: i,
					folder: "",
				})),
	get_character_asset_version: () => null,
	set_character_asset_version: () => null,
	create_character: ({ input }) => {
		const c = character(uid("ch"), input.name, input.description ?? "");
		characters.push(c);
		return c;
	},
	// 출연진 → 캐릭터 복사 (M48-9)
	copy_cast_to_character: ({ castMemberId }) => {
		const m = castLookup.find(castMemberId as string);
		const c = character(uid("ch"), m?.name ?? "?", (m as { description?: string } | undefined)?.description ?? "");
		characters.push(c);
		return c;
	},
	toggle_favorite_character: ({ id, isFavorite }) => {
		const c = characters.find((c) => c.id === id);
		if (c) c.favorite = isFavorite;
		return null;
	},
	create_conversation: ({ input }) => view(addConv({ ...input, meta: input.meta ?? null }, 0)),
	delete_conversation: ({ id }) => {
		convs.splice(convs.indexOf(conv(id)), 1);
		// 대화방 폰은 대화방과 같이 지워진다 (FK CASCADE)
		for (const h of convs.filter((x) => x.hostConversationId === id)) convs.splice(convs.indexOf(h), 1);
		return null;
	},
	// ---- 대화방 폰 (host_conversation_id) ----
	list_chat_phone_contacts: ({ hostConversationId }) => chatPhoneChars.filter((c) => c.hostConversationId === hostConversationId),
	add_chat_phone_contact: ({ hostConversationId, characterId }) => {
		let c = chatPhoneChars.find((x) => x.hostConversationId === hostConversationId && x.characterId === characterId);
		if (!c) chatPhoneChars.push((c = { hostConversationId: String(hostConversationId), characterId: String(characterId), status: "", sortOrder: chatPhoneChars.length, createdAt: now() }));
		return c;
	},
	remove_chat_phone_contact: ({ hostConversationId, characterId }) => {
		const i = chatPhoneChars.findIndex((x) => x.hostConversationId === hostConversationId && x.characterId === characterId);
		if (i >= 0) chatPhoneChars.splice(i, 1);
		return null;
	},
	set_chat_phone_contact_status: ({ hostConversationId, characterId, status }) => {
		const c = chatPhoneChars.find((x) => x.hostConversationId === hostConversationId && x.characterId === characterId);
		if (c) c.status = String(status);
		return null;
	},
	// 폰 단체 채팅방 (M68)
	create_phone_group: ({ ownerKind, ownerId, hostConversationId, title, members, withOwner }) => {
		const list = members as { kind: string; id: string }[];
		if (list.length < 2) throw new Error("단체 채팅방에는 두 명 이상을 초대하세요");
		const host = hostConversationId ? conv(String(hostConversationId)) : null;
		const owner = host ? { kind: "persona", id: host.personaId } : { kind: String(ownerKind), id: String(ownerId) };
		const meta = { phone: { owner, contact: { kind: "group", id: uid("g") }, group: { members: list, withOwner: withOwner !== false } } };
		const charId = list.find((m) => m.kind === "character")?.id ?? host?.characterId ?? "";
		const name = String(title).trim() || list.map((m) => memberName(m)).join(", ");
		return view(addConv({ title: name, characterId: charId, personaId: owner.kind === "persona" ? owner.id : "min", mode: "phone", meta, hostConversationId: host?.id ?? null }, 0));
	},
	set_phone_group_members: ({ conversationId, members, withOwner }) => {
		const c = conv(String(conversationId));
		if ((members as unknown[]).length < 2) throw new Error("단체 채팅방에는 두 명 이상을 초대하세요");
		const meta = structuredClone((c.meta ?? {}) as { phone: { group: { members: unknown; withOwner?: boolean } } });
		meta.phone.group.members = members;
		meta.phone.group.withOwner = withOwner !== false;
		c.meta = meta as never;
		return view(c);
	},
	open_chat_phone_conversation: ({ hostConversationId, contactKind, contactId }) => {
		const host = conv(String(hostConversationId));
		const custom = contactKind === "cast";
		const found = convs.find((x) => {
			if (x.hostConversationId !== hostConversationId) return false;
			const m = (x.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			return custom ? m?.kind === "cast" && m.id === contactId : !m && x.characterId === contactId;
		});
		if (found) return view(found);
		const cc = custom ? castLookup.find(String(contactId)) : null;
		if (custom && !cc) throw new Error("연락처를 찾을 수 없습니다");
		const name = cc?.name ?? characters.find((c) => c.id === contactId)?.name ?? "폰";
		const meta = cc ? { phone: { owner: { kind: "persona", id: host.personaId }, contact: { kind: "cast", id: cc.id } } } : null;
		return view(addConv({ title: name, characterId: cc ? host.characterId : String(contactId), personaId: host.personaId, mode: "phone", meta, hostConversationId: host.id }, 0));
	},
	// 대화방 폰 선톡 스위치 (M52-1): 켜면 폰 대화를 만들고 meta.phone.proactive
	set_chat_phone_proactive: (args) => {
		const { hostConversationId, contactKind, contactId, enabled } = args;
		const custom = contactKind === "cast";
		let found = convs.find((x) => {
			if (x.hostConversationId !== hostConversationId) return false;
			const m = (x.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			return custom ? m?.kind === "cast" && m.id === contactId : m?.kind !== "cast" && x.characterId === contactId;
		});
		if (!found && !enabled) return null;
		if (!found) {
			const opened = chatHandlers.open_chat_phone_conversation(args) as { id: string };
			found = conv(opened.id);
		}
		const meta = (found.meta ?? {}) as { phone?: Record<string, unknown> };
		found.meta = { ...meta, phone: { ...(meta.phone ?? {}), proactive: !!enabled } };
		return view(found);
	},
	// 변수 정의 (5-F-4-3): 실제로는 백엔드가 이름 겹침·범위를 확인하고 다듬는다
	get_character_var_defs: ({ characterId }) => varDefs.get(String(characterId)) ?? [],
	set_character_var_defs: ({ characterId, defs }) => {
		const list = (defs as { key: string; aiWrite?: boolean; aiRead?: boolean }[]).map((d) => ({ ...d, key: d.key.trim(), aiRead: d.aiRead || !!d.aiWrite }));
		if (list.some((d) => !d.key)) throw new Error("변수 이름이 비어 있음");
		if (new Set(list.map((d) => d.key)).size !== list.length) throw new Error("같은 이름의 변수가 둘");
		varDefs.set(String(characterId), list);
		return list;
	},
	// 상태창 틀 (5-F-4-5)
	get_character_status_template: ({ characterId }) => statusTemplates.get(String(characterId)) ?? null,
	set_character_status_template: ({ characterId, template }) => {
		const t = typeof template === "string" && template.trim() ? template : null;
		if (t) statusTemplates.set(String(characterId), t);
		else statusTemplates.delete(String(characterId));
		return null;
	},
	// 실제로는 휴지통으로 (trash.ts가 감쌈). 대기열 확인용으로 조금 걸린다 (5-E-28)
	delete_character: async ({ id }) => {
		await new Promise((r) => setTimeout(r, 700));
		const i = characters.findIndex((c) => c.id === id);
		if (i >= 0) characters.splice(i, 1);
		return null;
	},
	rename_conversation: ({ id, title }) => ((conv(id).title = title), null),
	set_conversation_pinned: ({ id, pinned }) => ((conv(id).pinned = pinned), null),
	get_character_stats: ({ characterId }) => {
		const ids = new Set(convs.filter((c) => c.characterId === characterId).map((c) => c.id));
		const mine = messages.filter((m) => ids.has(m.conversationId));
		const weekdays = [0, 0, 0, 0, 0, 0, 0];
		for (const m of mine) weekdays[new Date(m.createdAt).getDay()]++;
		return { conversations: ids.size, messages: mine.length, chatSeconds: mine.length * 95, weekdays, firstAt: mine.length ? Math.min(...mine.map((m) => m.createdAt)) : null, lastAt: mine.length ? Math.max(...mine.map((m) => m.createdAt)) : null };
	},
	find_conversations_by_message: ({ characterId, text }) => {
		const t = String(text).toLowerCase();
		return messages
			.filter((m) => m.content.toLowerCase().includes(t))
			.filter((m) => {
				const c = convs.find((x) => x.id === m.conversationId);
				return !!c && (!characterId || c.characterId === characterId);
			})
			.map((m) => ({ conversationId: m.conversationId, messageId: m.id, snippet: m.content.replace(/\s+/g, " ").slice(0, 60) }));
	},
	set_conversation_read_mode: ({ id, on }) => ((conv(id).readMode = on), null),
	move_conversation: ({ id, folderId }) => ((conv(id).folderId = folderId), null),
	set_conversation_options: ({ id, options }) => (Object.assign(conv(id), options), view(conv(id))),
	set_conversation_worldinfo: ({ id, bookIds }) => ((conv(id).worldInfoIds = bookIds as string[]), view(conv(id))),
	set_conversation_images_enabled: ({ conversationId, enabled }) => ((conv(conversationId).imagesEnabled = enabled), null),
	duplicate_conversation: ({ id }) => {
		const src = conv(id);
		const { id: _omit, ...rest } = src;
		void _omit;
		const c = addConv({ ...rest, title: `${src.title} (복제)`, pinned: false } as never, 0);
		for (const m of msgsOf(id)) messages.push({ ...m, id: uid("m"), conversationId: c.id });
		return view(c);
	},
	copy_conversation_as_chat: ({ id }) => {
		const src = conv(id);
		const { id: _omit, ...rest } = src;
		void _omit;
		const c = addConv({ ...rest, title: `${src.title} (대화)`, mode: "chat", pinned: false } as never, 0);
		for (const m of msgsOf(id)) messages.push({ ...m, id: uid("m"), conversationId: c.id });
		return view(c);
	},
	export_game_session: () => 0,
	copy_game_to_character: () => ({ character: characters[0], bookId: "b", conversation: null }),
	timeline_phone: ({ active }) => ({ active: !!active, policyPending: false }),
	timeline_transition: () => null,
	branch_conversation: ({ id, messageId }) => {
		const src = conv(id);
		const list = msgsOf(id);
		const upto = list.findIndex((m) => m.id === messageId);
		const { id: _omit, ...rest } = src;
		void _omit;
		const branchMeta = { ...((src.meta as object) ?? {}), branch: { parentId: id, messageId, seq: list[upto].seq } };
		const c = addConv({ ...rest, title: `${src.title} · #${list[upto].seq} 분기`, pinned: false, readMode: false, meta: branchMeta } as never, 0);
		for (const m of list.slice(0, upto + 1)) messages.push({ ...m, id: uid("m"), conversationId: c.id });
		return view(c);
	},
	export_conversation: ({ id }) => msgsOf(id as string).length,
	// 첨부는 미리보기가 되도록 data: 주소를 그대로 경로로 씀
	store_dropped_file: ({ dataBase64 }) => (dataBase64 as string),
	display_messages: ({ conversationId, items }) => {
		const c = conv(conversationId as string);
		const ch = characters.find((x) => x.id === c.characterId)?.name ?? "";
		// 화면에만 쓰는 정규식(전역·이 캐릭터)을 흉내 낸다. "상태창으로" 고른 것은 백엔드처럼 status:<id>로 감싼다 (5-F-5-1)
		const scripts = regex.filter(
			(r) =>
				r.enabled &&
				r.target === "display" &&
				(r.scope === "global" ||
					(r.scope === "character" && r.scopeId === c.characterId) ||
					(r.scope === "preset" && !!c.promptPresetId && r.scopeId === c.promptPresetId)),
		);
		const run = (text: string) => {
			const pins: { id: string; out: string }[] = [];
			let cur = scripts.reduce((t, r) => {
				const m = /^\/(.*)\/([a-z]*)$/s.exec(r.findRegex);
				let re: RegExp;
				try {
					re = m ? new RegExp(m[1], m[2]) : new RegExp(r.findRegex);
				} catch {
					return t;
				}
				const pin = !!(r.extraJson as { statusWindow?: boolean } | null)?.statusWindow;
				return t.replace(re, (...g) => {
					const out = r.replaceString.replace(/\{\{match\}\}/gi, g[0]).replace(/\$(\d+)/g, (_, n) => g[Number(n)] ?? "");
					if (!pin) return out;
					const idx = pins.length;
					pins.push({ id: r.id, out });
					return `\x00SCPIN_${idx}\x00`;
				});
			}, text);
			for (const [idx, p] of pins.entries()) {
				cur = cur.replace(`\x00SCPIN_${idx}\x00`, `\n\n<div data-sc-pin="status:${p.id}">${p.out}</div><!--/sc-pin-->\n\n`);
			}
			return cur;
		};
		return (items as { content: string }[]).map((i) => run(i.content.replace(/\{\{char\}\}|<bot>/gi, ch).replace(/\{\{user\}\}|<user>/gi, "Min")));
	},
	context_usage: ({ conversationId }) => {
		const c = conv(conversationId as string);
		const msgs = msgsOf(conversationId as string).filter((m) => !(m.meta as { hidden?: boolean } | null)?.hidden);
		const history = msgs.reduce((n, m) => n + Math.ceil(m.content.length / 1.5), 0);
		const presetId = c.promptPresetId || "default";
		return {
			used: 640 + history,
			system: 640,
			systemParts: { worldInfo: 180, base: 380, plugins: 80 },
			history,
			historyCount: msgs.length,
			unsummarizedDropped: 0,
			limit: 8192,
			reserved: 1024,
			presetId,
			presetName: presetId === "default" ? "기본 배치" : presetId,
			apiFormat: "gemini",
			baseUrl: "https://generativelanguage.googleapis.com/v1beta",
			plugins: [],
			// 회상 표시 확인용 (3-C-5-2): 같은 캐릭터의 다른 대화 첫 메시지 하나
			memoryRecall: (() => {
				const other = convs.find((x) => x.characterId === c.characterId && x.id !== c.id && x.mode !== "phone");
				const first = other ? msgsOf(other.id)[0] : undefined;
				return other && first
					? { status: "used", reason: null, tokens: 120, hits: [{ conversationId: other.id, conversationTitle: other.title, firstMessageId: first.id, lastMessageId: first.id, score: 0.8, tokens: 120 }] }
					: null;
			})(),
			summary: null,
			cache: {
				stablePrefixTokens: 640 + history,
				historyTruncated: false,
				midChatInjection: false,
				hasVolatileTimeMacro: false,
				hasDynamicWiBeforeChat: false,
				hasVarsInSystem: false,
				lastCachedTokens: null,
				lastModel: "gemini-3.7-flash",
				lastResponseAt: null,
				prefixChanged: false,
				prefixChangedParts: [],
				lastMissChangedParts: [],
				lastMissGapMs: null,
				hadEarlierHit: false,
				memoryStaticChanged: false,
				memoryCacheBreakReason: null,
				// 최근 응답 캐시 기록 표시용 예시 (첫 응답은 캐시 없음 → 이후 적중, 중간에 한 번 끊김)
				recent: [
					[1800, 0],
					[2100, 1536],
					[2350, 1792],
					[2600, 0],
					[2900, 2304],
				].map(([inputTokens, cachedTokens], i) => ({ messageId: `mock-cache-${i}`, at: Date.now() - (5 - i) * 60_000, model: "gemini-3.7-flash", inputTokens, cachedTokens, cacheWriteTokens: null })),
			},
		};
	},
	update_message_meta: ({ id, meta }) => {
		const m = messages.find((x) => x.id === id);
		if (m) m.meta = meta as never;
		return null;
	},
	set_conversation_cover: ({ id, path }) => {
		const c = conv(id);
		const meta: Record<string, unknown> = { ...((c.meta as object) ?? {}) };
		if (path) meta.cover = "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 10"><rect width="16" height="10" fill="#7fb7a4"/></svg>');
		else delete meta.cover;
		c.meta = meta as never;
		return c;
	},
	patch_conversation_meta: ({ id, patch }) => {
		const c = conv(id);
		const meta: Record<string, unknown> = { ...((c.meta as object) ?? {}) };
		for (const [k, v] of Object.entries(patch as object)) {
			if (v === null) delete meta[k];
			else meta[k] = v;
		}
		c.meta = meta as never;
		c.updatedAt = now();
		return view(c);
	},
	delete_messages: ({ ids }) => {
		let n = 0;
		for (const id of ids as string[]) {
			const i = messages.findIndex((m) => m.id === id);
			if (i >= 0) {
				messages.splice(i, 1);
				n++;
			}
		}
		return n;
	},
	list_conversation_folders: ({ characterId }) => folders.filter((f) => f.characterId === characterId),
	create_conversation_folder: ({ characterId, name }) => {
		const f = { id: uid("f"), characterId, name, sortOrder: folders.length, createdAt: now(), updatedAt: now() };
		folders.push(f);
		return f;
	},
	rename_conversation_folder: ({ id, name }) => {
		const f = folders.find((f) => f.id === id);
		if (f) f.name = name;
		return null;
	},
	delete_conversation_folder: ({ id }) => {
		folders.splice(
			folders.findIndex((f) => f.id === id),
			1,
		);
		for (const c of convs) if (c.folderId === id) c.folderId = null;
		return null;
	},
	get_messages: ({ conversationId }) => msgsOf(conversationId),
	list_quick_reply_sets: () => quickReplySets,
	upsert_quick_reply_set: ({ input }) => {
		const id = (input.id as string | null) || uid("qr");
		const saved = { ...input, id, scopeId: input.scope === "global" ? null : input.scopeId, createdAt: now(), updatedAt: now() };
		quickReplySets = quickReplySets.some((s) => s.id === id) ? quickReplySets.map((s) => (s.id === id ? saved : s)) : [...quickReplySets, saved];
		return saved;
	},
	delete_quick_reply_set: ({ id }) => ((quickReplySets = quickReplySets.filter((s) => s.id !== id)), null),
	export_quick_reply_set: () => null,
	read_quick_reply_files: () => [[], []],
	// /gen (5-E-20-5): 지시를 받아 짧은 글을 돌려줌
	slash_generate: async ({ prompt }) => {
		if (String(prompt).includes("천천히")) await sleep(3000);
		// "한번실패"가 든 지시는 처음 한 번 실패 (5-E-20-6-11 다시 실행 확인용)
		if (String(prompt).includes("한번실패") && !failedOnce.has(String(prompt))) {
			failedOnce.add(String(prompt));
			throw { code: "AI_PROVIDER_ERROR", category: "AI_PROVIDER", message: "가짜 공급자 오류 (한 번만)", retryable: true };
		}
		return {
			text: `(가짜 AI) ${String(prompt).slice(0, 40)}에 대한 글`,
			truncated: String(prompt).includes("잘림"),
			prompt: { chatOptions: { temperature: 1, stream: false }, messages: [{ role: "system", content: "[가짜 맥락] 세라피나 설정·대화 기록", token: 0, images: [] }, { role: "user", content: String(prompt), token: 0, images: [] }] },
		};
	},
	save_message_prompt: ({ messageId, prompt }) => ((mockPrompts[String(messageId)] = prompt), null),
	slash_cancel: () => true,
	// 송금 카드 받기·돌려주기 (5-K-2)
	set_phone_transfer_status: ({ messageId, status }) => {
		const m = messages.find((x) => x.id === messageId);
		const cur = (m?.meta as { transfer?: { status?: string } } | null)?.transfer?.status ?? "pending";
		if (!m || cur !== "pending") return false;
		m.meta = { ...(m.meta as object), transfer: { status, at: now() } } as typeof m.meta;
		return true;
	},
	append_message: ({ input }) => {
		const c = conv(input.conversationId);
		const m = addMsg(c, input.role, input.content, 0, input.meta ?? {});
		m.name = input.name ?? m.name;
		return m;
	},
	update_message: ({ id, content, meta }) => {
		const m = messages.find((m) => m.id === id);
		if (m) Object.assign(m, { content, meta, updatedAt: now() });
		return null;
	},
	set_message_persona: ({ messageId, personaId }) => {
		const m = messages.find((x) => x.id === messageId);
		const p = personas.find((x) => x.id === personaId);
		if (m && p) {
			const prev = (m.meta && typeof m.meta === "object" ? m.meta : {}) as Record<string, unknown>;
			m.name = p.name;
			m.meta = { ...prev, sender: { type: "user", name: p.name, id: p.id, kind: "persona" } } as never;
			m.updatedAt = now();
		}
		return m ?? null;
	},
	delete_message: ({ id }) => {
		messages.splice(
			messages.findIndex((m) => m.id === id),
			1,
		);
		return null;
	},
	// 보낼 프롬프트 미리보기 (5-O-1)
	preview_prompt: ({ conversationId, draft }) => {
		const c = convs.find((x) => x.id === conversationId);
		const ch = characters.find((x) => x.id === c?.characterId);
		return {
			chatOptions: {},
			messages: [
				{ role: "system", content: "[앱 규칙] 캐릭터를 연기한다.", token: 12, source: { kind: "preset", name: "Main Prompt" } },
				{ role: "system", content: "엘도리아는 고대의 숲이다.", token: 18, source: { kind: "world_info" } },
				{ role: "system", content: ch?.description ?? "", token: 48, source: { kind: "character" } },
				...(String(draft ?? "").trim() ? [{ role: "user", content: String(draft), token: 6, source: { kind: "user_input" } }] : []),
			],
		};
	},
	get_message_prompt: ({ messageId }) => {
		if (mockPrompts[String(messageId)]) return mockPrompts[String(messageId)];
		const m = messages.find((m) => m.id === messageId);
		if (!m || !(m.meta as { info?: { genStarted?: number } })?.info?.genStarted) return null;
		return {
			chatOptions: {},
			messages: [
				{ role: "system", content: "[앱 규칙] 캐릭터를 연기한다.", token: 12, source: { kind: "preset", name: "Main Prompt" } },
				{ role: "system", content: "엘도리아는 고대의 숲이다.", token: 18, source: { kind: "world_info", entries: [{ entryId: "we1", bookId: "wb1", title: "엘도리아", reason: "constant" }, { entryId: "we2", bookId: "wb1", title: "숲의 오두막", reason: "keyword", key: "오두막" }] } },
				{ role: "system", content: characters[0].description, token: 48, source: { kind: "character" } },
				{ role: "user", content: "여기가 어디죠?", token: 6, source: { kind: "user_input" } },
			],
		};
	},
	chat_send: async ({ conversationId, text, attachments, onEvent }): Promise<ChatTurn_Serialize> => {
		const c = conv(conversationId);
		let user: Message_Serialize | null = null;
		const files = (attachments as string[] | undefined) ?? [];
		if (text.trim() || files.length) user = addMsg(c, "user", text.trim(), 0, files.length ? { attachments: files } : {});
		// 빈 보내기는 사용자 메시지 없이 새 AI 메시지 (5-E-26 — 이어 쓰기는 chat_continue)
		const r = await generate(conversationId, onEvent);
		const assistant = addMsg(c, "assistant", r.content, 0, { info: r.info });
		c.updatedAt = now();
		return { user, assistant };
	},
	// 이어서 응답 받기: 마지막 AI 메시지 뒤에 이어 붙인다 (없으면 새 메시지)
	chat_continue: async ({ conversationId, onEvent }): Promise<ChatTurn_Serialize> => {
		const c = conv(conversationId);
		const user: Message_Serialize | null = null;
		const last = msgsOf(conversationId).at(-1);
		if (last?.role === "assistant" && !(last.meta as { hidden?: boolean } | null)?.hidden) {
			const r = await generate(conversationId, onEvent);
			const meta = { ...((last.meta as Record<string, unknown>) ?? {}), info: r.info } as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
			const content = last.content + r.content;
			if (meta.swipes?.length) meta.swipes = meta.swipes.map((s: { content: string }, i: number) => (i === (meta.swipeId ?? 0) ? { ...s, content } : s));
			Object.assign(last, { content, meta, updatedAt: now() });
			c.updatedAt = now();
			return { user: null, assistant: { ...last } };
		}
		const r = await generate(conversationId, onEvent);
		const assistant = addMsg(c, "assistant", r.content, 0, { info: r.info });
		c.updatedAt = now();
		return { user, assistant };
	},
	chat_regenerate: async ({ conversationId, swipe, onEvent }): Promise<ChatTurn_Serialize> => {
		const last = msgsOf(conversationId).at(-1);
		if (!last || last.role !== "assistant") throw { code: "INVALID_INPUT", category: "VALIDATION", message: "다시 만들 AI 메시지가 없음", retryable: false };
		const r = await generate(conversationId, onEvent);
		const meta = { ...((last.meta as Record<string, unknown>) ?? {}) } as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
		if (swipe) {
			const swipes = meta.swipes?.length ? [...meta.swipes] : [{ content: last.content, meta: {} }];
			swipes.push({ content: r.content, meta: { info: r.info } });
			Object.assign(meta, { swipes, swipeId: swipes.length - 1, info: r.info });
		} else {
			delete meta.swipes;
			delete meta.swipeId;
			meta.info = r.info;
		}
		Object.assign(last, { content: r.content, meta, updatedAt: now() });
		return { user: null, assistant: { ...last } };
	},
	chat_cancel: ({ conversationId }) => {
		const s = running.get(conversationId);
		if (s) s.cancelled = true;
		return !!s;
	},
};

// localStorage.mockLarge = "1" 이면 큰 서재로 (Q7 UI 반응 시간 재기): 캐릭터 1000 · 대화 2000 · 메시지 2000개짜리 대화 하나
if (typeof localStorage !== "undefined" && localStorage.getItem("mockLarge") === "1") {
	for (let i = 0; i < 1000; i++) characters.push(character(`big${i}`, `캐릭터 ${i}`, "설명 ".repeat(40), { tags: [`태그${i % 20}`] }));
	for (let i = 0; i < 2000; i++) {
		const c = addConv({ title: `대화 ${i}`, characterId: `big${i % 1000}` }, 60 + i);
		messages.push({ id: uid("m"), conversationId: c.id, seq: 1, role: "user", name: "Min", content: `대화 ${i}의 첫 말`, characterId: null, meta: null, createdAt: c.createdAt, updatedAt: c.createdAt });
	}
	const long = addConv({ title: "긴 대화 (2000)", characterId: "sera", pinned: true }, 1);
	const start = now() - 3000 * MIN;
	for (let i = 0; i < 2000; i++) {
		const t = start + i * MIN;
		const ai = i % 2 === 1;
		messages.push({
			id: uid("m"),
			conversationId: long.id,
			seq: i + 1,
			role: ai ? "assistant" : "user",
			name: ai ? "Seraphina" : "Min",
			content: ai ? `*세라피나가 고개를 끄덕인다.* "${i}번째 대답이에요. **숲**은 오늘도 조용해요."` : `${i}번째 말`,
			characterId: ai ? "sera" : null,
			meta: (ai ? { info: { model: "gemini-3.7-flash" } } : {}) as Message_Serialize["meta"],
			createdAt: t,
			updatedAt: t,
		});
	}
}

/** 설정 화면 가짜 백엔드가 같은 데이터를 쓰도록 */
export const mockData ={ characters, personas, presets, apis, regex, convs, messages, uid, now };

function aiNotesView() {
	const note = (id: string, kind: string, key: string, text: string, source = "ai") => ({ id, kind, key, text, source, createdAt: 0, updatedAt: 0 });
	const row = (n: ReturnType<typeof note>, o: { inBlock?: boolean; pinned?: boolean; order?: number | null; similarTo?: string | null } = {}) => ({
		live: { note: n, messageId: n.source === "ai" ? "m1" : null, seq: 1, order: o.order ?? null, pinned: o.pinned ?? false },
		inBlock: o.inBlock ?? true,
		similarTo: o.similarTo ?? null,
	});
	return {
		notes: [
			row(note("u1", "rule", "tone", "Speak casually with the user.", "user"), { order: 0 }),
			row(note("n1", "goal", "find-sister", "Find Mina's sister before the festival ends."), { pinned: true }),
			row(note("n2", "goal", "search-sister", "Mina must find her lost sister."), { similarTo: "n1" }),
			row(note("n3", "turn", "inn-betrayal", "The innkeeper sold them out; Mina no longer trusts locals."), { inBlock: false }),
		],
		ended: [{ note: note("n0", "goal", "escape-city", "Escape the city."), reason: "merged", into: "find-sister", messageId: "m1", endedAt: 0 }],
		dropped: [{ messageId: "m1", seq: 3, note: { kind: "turn", key: "inn-betrayal", text: "The innkeeper betrayed them again.", reason: "repeat_event" } }],
	};
}
