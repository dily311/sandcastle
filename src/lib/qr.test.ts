import { describe, expect, it } from "vitest";
import { encodeQr, qrSvgPath, type QrMatrix } from "./qr";

function moduleAt(qr: QrMatrix, r: number, c: number): boolean {
	return qr.modules[r * qr.size + c];
}

function expectFinderAt(qr: QrMatrix, top: number, left: number) {
	for (let dr = 0; dr < 7; dr++) {
		for (let dc = 0; dc < 7; dc++) {
			const dist = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
			const expected = dist !== 2;
			expect(moduleAt(qr, top + dr, left + dc), `finder (${top + dr},${left + dc})`).toBe(expected);
		}
	}
}

describe("QR code generator", () => {
	it("draws valid finder patterns, separators, timing patterns, and dark module", () => {
		const qr = encodeQr("hello world", "M");
		expect(qr.version).toBe(1);
		expect(qr.size).toBe(21);
		expect(qr.modules).toHaveLength(21 * 21);

		expectFinderAt(qr, 0, 0);
		expectFinderAt(qr, 0, qr.size - 7);
		expectFinderAt(qr, qr.size - 7, 0);

		// Separators around top-left finder
		for (let i = 0; i < 8; i++) {
			expect(moduleAt(qr, 7, i)).toBe(false);
			expect(moduleAt(qr, i, 7)).toBe(false);
		}

		// Timing patterns
		for (let i = 8; i < qr.size - 8; i++) {
			expect(moduleAt(qr, 6, i)).toBe(i % 2 === 0);
			expect(moduleAt(qr, i, 6)).toBe(i % 2 === 0);
		}

		// Mandatory dark module at (4*version + 9, 8)
		expect(moduleAt(qr, 4 * qr.version + 9, 8)).toBe(true);
	});

	it("is deterministic and produces clean SVG path with quiet zone", () => {
		const a = encodeQr("https://192.168.0.12:48210/#p=pair-123.boot-token-abc", "M");
		const b = encodeQr("https://192.168.0.12:48210/#p=pair-123.boot-token-abc", "M");
		expect(a).toEqual(b);

		const svg = qrSvgPath(a, 4);
		expect(svg.totalSize).toBe(a.size + 8);
		expect(svg.viewBox).toBe(`0 0 ${a.size + 8} ${a.size + 8}`);
		expect(svg.path).toMatch(/^M\d+ \d+h\d+v1h-\d+z/);
		// Quiet zone coordinates must start at >= 4
		expect(svg.path).not.toMatch(/M[0-3] /);
		// Must not embed any raw colors
		expect(svg.path).not.toMatch(/#|rgb|hsl|oklch/i);
	});

	it("encodes long sandcastle-link://v1 URIs and 350+ UTF-8 byte payloads", () => {
		const appUri =
			"sandcastle-link://v1?hostName=%EC%83%8C%EB%93%9C%EC%BA%90%EC%8A%AC+PC&addresses=192.168.0.12,100.80.12.34,fd7a:115c:a1e0::1&port=48210&spkiSha256=" +
			"a".repeat(64) +
			"&pairingId=0194f012-3456-789a-bcde-f0123456789a&appQrCode=" +
			"B".repeat(44) +
			"&defaultRole=chat";
		const qrApp = encodeQr(appUri, "M");
		expect(qrApp.version).toBeGreaterThanOrEqual(7);
		expect(qrApp.size).toBe(qrApp.version * 4 + 17);
		expectFinderAt(qrApp, 0, 0);
		expectFinderAt(qrApp, 0, qrApp.size - 7);
		expectFinderAt(qrApp, qrApp.size - 7, 0);

		const browserUrl = `https://192.168.0.12:48210/#p=0194f012-3456-789a-bcde-f0123456789a.${"Z".repeat(43)}`;
		const qrBrowser = encodeQr(browserUrl, "M");
		expect(qrBrowser.size).toBe(qrBrowser.version * 4 + 17);
		expectFinderAt(qrBrowser, 0, 0);

		// 380+ UTF-8 bytes payload
		const longPayload = "sandcastle-link://v1?note=" + "한글테스트".repeat(26) + "&p=" + "x".repeat(40);
		expect(new TextEncoder().encode(longPayload).length).toBeGreaterThan(350);
		const qrLongL = encodeQr(longPayload, "L");
		const qrLongM = encodeQr(longPayload, "M");
		expect(qrLongL.version).toBeGreaterThanOrEqual(10);
		expect(qrLongM.version).toBeGreaterThanOrEqual(12);
		expect(qrLongL.modules).toHaveLength(qrLongL.size * qrLongL.size);
		expect(qrLongM.modules).toHaveLength(qrLongM.size * qrLongM.size);
	});

	it("writes matching duplicate format and version info strips across versions", () => {
		for (const [payload, ec] of [
			["hi", "L"],
			["sandcastle-link://v1?id=" + "a".repeat(160), "M"],
			["https://192.168.0.12:48210/#p=" + "b".repeat(360), "M"],
		] as const) {
			const qr = encodeQr(payload, ec);
			const s = qr.size;
			// Read format info copy 1 (bits 14..0)
			const copy1: boolean[] = [];
			for (let i = 0; i <= 5; i++) copy1.push(moduleAt(qr, 8, i));
			copy1.push(moduleAt(qr, 8, 7));
			copy1.push(moduleAt(qr, 8, 8));
			copy1.push(moduleAt(qr, 7, 8));
			for (let i = 5; i >= 0; i--) copy1.push(moduleAt(qr, i, 8));

			// Read format info copy 2 (bits 14..0)
			const copy2: boolean[] = [];
			for (let i = 0; i < 7; i++) copy2.push(moduleAt(qr, s - 1 - i, 8));
			for (let i = 0; i < 8; i++) copy2.push(moduleAt(qr, 8, s - 8 + i));

			expect(copy1).toEqual(copy2);

			// For V7+, top-right and bottom-left version info blocks must be transposes of each other
			if (qr.version >= 7) {
				for (let i = 0; i < 18; i++) {
					const a = Math.floor(i / 3);
					const b = s - 11 + (i % 3);
					expect(moduleAt(qr, a, b)).toBe(moduleAt(qr, b, a));
				}
			}
		}
	});

	it("throws RangeError when payload exceeds maximum supported version capacity", () => {
		expect(() => encodeQr("a".repeat(1200), "L")).toThrow(RangeError);
	});
});
