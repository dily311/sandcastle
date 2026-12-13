/**
 * 메시지 텍스트의 대략적인 토큰 수 추정 (cl100k_base 근사).
 */
export function estimateTokens(text: string): number {
	const s = text.trim();
	if (!s) return 0;
	let tokens = 0;
	let asciiRun = 0;
	for (const ch of s) {
		const cp = ch.codePointAt(0) ?? 0;
		if (cp < 0x80) {
			asciiRun++;
		} else {
			if (asciiRun > 0) {
				tokens += Math.ceil(asciiRun / 4);
				asciiRun = 0;
			}
			tokens += 1;
		}
	}
	if (asciiRun > 0) tokens += Math.ceil(asciiRun / 4);
	return Math.max(1, tokens);
}
