/**
 * 메시지 텍스트의 대략적인 토큰 수 추정 (cl100k_base 근사).
 * 백엔드에서 저장한 정확한 토큰 수(`meta.info.tokens` / `outputTokens`)가 없는
 * 사용자 메시지나 이전 메시지에 사용한다.
 */
export function estimateTokens(text: string): number {
	const s = text.trim();
	if (!s) return 0;
	let tokens = 0;
	let asciiRun = 0;
	for (const ch of s) {
		const cp = ch.codePointAt(0) ?? 0;
		// ASCII 문자(영문·숫자·공백·문장부호)는 평균 ~4자당 1토큰
		if (cp < 0x80) {
			asciiRun++;
		} else {
			if (asciiRun > 0) {
				tokens += Math.ceil(asciiRun / 4);
				asciiRun = 0;
			}
			// 한글·CJK·이모지 등은 대략 1~1.2토큰
			tokens += 1;
		}
	}
	if (asciiRun > 0) tokens += Math.ceil(asciiRun / 4);
	return Math.max(1, tokens);
}
