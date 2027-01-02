export type QrEcLevel = "L" | "M";

export interface QrMatrix {
	version: number;
	size: number;
	/** Row-major boolean array (`size * size`), where `true` is a dark module. */
	modules: boolean[];
}

export interface QrSvg {
	viewBox: string;
	path: string;
	totalSize: number;
}

type EcBlockSpec = readonly [ecPerBlock: number, blocks1: number, data1: number, blocks2: number, data2: number];

/**
 * ISO/IEC 18004 Table 9 error correction block definitions for Versions 1-20.
 * Supports up to 858 UTF-8 bytes at Level L and 666 UTF-8 bytes at Level M.
 */
const EC_SPECS: Record<QrEcLevel, readonly EcBlockSpec[]> = {
	L: [
		[7, 1, 19, 0, 0], // V1
		[10, 1, 34, 0, 0], // V2
		[15, 1, 55, 0, 0], // V3
		[20, 1, 80, 0, 0], // V4
		[26, 1, 108, 0, 0], // V5
		[18, 2, 68, 0, 0], // V6
		[20, 2, 78, 0, 0], // V7
		[24, 2, 97, 0, 0], // V8
		[30, 2, 116, 0, 0], // V9
		[18, 2, 68, 2, 69], // V10
		[20, 4, 81, 0, 0], // V11
		[24, 2, 92, 2, 93], // V12
		[26, 4, 107, 0, 0], // V13
		[30, 3, 115, 1, 116], // V14
		[22, 5, 87, 1, 88], // V15
		[24, 5, 98, 1, 99], // V16
		[28, 1, 107, 5, 108], // V17
		[30, 5, 120, 1, 121], // V18
		[28, 3, 113, 4, 114], // V19
		[28, 3, 107, 5, 108], // V20
	],
	M: [
		[10, 1, 16, 0, 0], // V1
		[16, 1, 28, 0, 0], // V2
		[26, 1, 44, 0, 0], // V3
		[18, 2, 32, 0, 0], // V4
		[24, 2, 43, 0, 0], // V5
		[16, 4, 27, 0, 0], // V6
		[18, 4, 31, 0, 0], // V7
		[22, 2, 38, 2, 39], // V8
		[22, 3, 36, 2, 37], // V9
		[26, 4, 43, 1, 44], // V10
		[30, 1, 50, 4, 51], // V11
		[22, 6, 36, 2, 37], // V12
		[22, 8, 37, 1, 38], // V13
		[24, 4, 40, 5, 41], // V14
		[24, 5, 41, 5, 42], // V15
		[28, 7, 45, 3, 46], // V16
		[28, 10, 46, 1, 47], // V17
		[26, 9, 43, 4, 44], // V18
		[26, 3, 44, 11, 45], // V19
		[26, 3, 41, 13, 42], // V20
	],
};

/** ISO/IEC 18004 Annex E alignment pattern center coordinates for Versions 1-20. */
const ALIGNMENT_COORDS: readonly (readonly number[])[] = [
	[], // V1
	[6, 18], // V2
	[6, 22], // V3
	[6, 26], // V4
	[6, 30], // V5
	[6, 34], // V6
	[6, 22, 38], // V7
	[6, 24, 42], // V8
	[6, 26, 46], // V9
	[6, 28, 50], // V10
	[6, 30, 54], // V11
	[6, 32, 58], // V12
	[6, 34, 62], // V13
	[6, 26, 46, 66], // V14
	[6, 26, 48, 70], // V15
	[6, 26, 50, 74], // V16
	[6, 30, 54, 78], // V17
	[6, 30, 56, 82], // V18
	[6, 30, 58, 86], // V19
	[6, 34, 62, 90], // V20
];

const MAX_VERSION = EC_SPECS.L.length;

// GF(256) lookup tables with primitive polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11d).
const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
	let x = 1;
	for (let i = 0; i < 255; i++) {
		GF_EXP[i] = x;
		GF_LOG[x] = i;
		x <<= 1;
		if (x & 0x100) x ^= 0x11d;
	}
	for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
}

function gfMul(a: number, b: number): number {
	return a === 0 || b === 0 ? 0 : GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGeneratorPoly(degree: number): Uint8Array {
	let poly = new Uint8Array([1]);
	for (let i = 0; i < degree; i++) {
		const next = new Uint8Array(poly.length + 1);
		const factor = GF_EXP[i];
		for (let j = 0; j < poly.length; j++) {
			next[j] ^= poly[j];
			next[j + 1] ^= gfMul(poly[j], factor);
		}
		poly = next;
	}
	return poly;
}

function rsComputeRemainder(data: Uint8Array, ecCount: number): Uint8Array {
	const gen = rsGeneratorPoly(ecCount);
	const rem = new Uint8Array(ecCount);
	for (let i = 0; i < data.length; i++) {
		const factor = data[i] ^ rem[0];
		rem.copyWithin(0, 1);
		rem[ecCount - 1] = 0;
		if (factor !== 0) {
			for (let j = 0; j < ecCount; j++) {
				rem[j] ^= gfMul(gen[j + 1], factor);
			}
		}
	}
	return rem;
}

function totalDataCodewords(spec: EcBlockSpec): number {
	return spec[1] * spec[2] + spec[3] * spec[4];
}

function selectVersion(byteLen: number, ecLevel: QrEcLevel): number {
	const specs = EC_SPECS[ecLevel];
	for (let v = 1; v <= MAX_VERSION; v++) {
		const countBits = v <= 9 ? 8 : 16;
		const neededBits = 4 + countBits + byteLen * 8;
		const capacityBits = totalDataCodewords(specs[v - 1]) * 8;
		if (neededBits <= capacityBits) return v;
	}
	throw new RangeError(`QR payload too large (${byteLen} bytes) for EC level ${ecLevel}`);
}

function buildDataCodewords(bytes: Uint8Array, version: number, capacityBytes: number): Uint8Array {
	const bits: number[] = [];
	const pushBits = (value: number, width: number) => {
		for (let i = width - 1; i >= 0; i--) bits.push((value >>> i) & 1);
	};

	// Byte mode indicator (0100) + byte length indicator (8 bits for V1-9, 16 bits for V10+).
	pushBits(0b0100, 4);
	pushBits(bytes.length, version <= 9 ? 8 : 16);
	for (let i = 0; i < bytes.length; i++) pushBits(bytes[i], 8);

	const capacityBits = capacityBytes * 8;
	const terminator = Math.min(4, capacityBits - bits.length);
	for (let i = 0; i < terminator; i++) bits.push(0);
	while (bits.length % 8 !== 0) bits.push(0);

	const out = new Uint8Array(capacityBytes);
	const byteCount = bits.length / 8;
	for (let i = 0; i < byteCount; i++) {
		let b = 0;
		for (let j = 0; j < 8; j++) b = (b << 1) | bits[i * 8 + j];
		out[i] = b;
	}
	const padBytes = [0xec, 0x11];
	for (let i = byteCount, p = 0; i < capacityBytes; i++, p ^= 1) {
		out[i] = padBytes[p];
	}
	return out;
}

function interleaveCodewords(data: Uint8Array, spec: EcBlockSpec): Uint8Array {
	const [ecPerBlock, blocks1, data1, blocks2, data2] = spec;
	const dataBlocks: Uint8Array[] = [];
	const ecBlocks: Uint8Array[] = [];
	let offset = 0;

	for (let i = 0; i < blocks1; i++) {
		const block = data.subarray(offset, offset + data1);
		offset += data1;
		dataBlocks.push(block);
		ecBlocks.push(rsComputeRemainder(block, ecPerBlock));
	}
	for (let i = 0; i < blocks2; i++) {
		const block = data.subarray(offset, offset + data2);
		offset += data2;
		dataBlocks.push(block);
		ecBlocks.push(rsComputeRemainder(block, ecPerBlock));
	}

	const totalLen = data.length + (blocks1 + blocks2) * ecPerBlock;
	const result = new Uint8Array(totalLen);
	let pos = 0;
	const maxDataLen = Math.max(data1, data2);
	for (let i = 0; i < maxDataLen; i++) {
		for (const block of dataBlocks) {
			if (i < block.length) result[pos++] = block[i];
		}
	}
	for (let i = 0; i < ecPerBlock; i++) {
		for (const block of ecBlocks) {
			result[pos++] = block[i];
		}
	}
	return result;
}

function formatBits(ecLevel: QrEcLevel, mask: number): number {
	const ecIndicator = ecLevel === "L" ? 0b01 : 0b00;
	const data = (ecIndicator << 3) | mask;
	let rem = data;
	for (let i = 0; i < 10; i++) {
		rem = (rem << 1) ^ (((rem >>> 9) & 1) * 0x537);
	}
	return ((data << 10) | rem) ^ 0x5412;
}

function versionBits(version: number): number {
	let rem = version;
	for (let i = 0; i < 12; i++) {
		rem = (rem << 1) ^ (((rem >>> 11) & 1) * 0x1f25);
	}
	return (version << 12) | rem;
}

function maskBit(mask: number, r: number, c: number): boolean {
	switch (mask) {
		case 0:
			return (r + c) % 2 === 0;
		case 1:
			return r % 2 === 0;
		case 2:
			return c % 3 === 0;
		case 3:
			return (r + c) % 3 === 0;
		case 4:
			return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
		case 5:
			return ((r * c) % 2) + ((r * c) % 3) === 0;
		case 6:
			return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
		default:
			return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
	}
}

function drawFunctionPatterns(version: number, size: number): { modules: Uint8Array; isFunction: Uint8Array } {
	const modules = new Uint8Array(size * size);
	const isFunction = new Uint8Array(size * size);
	const setFn = (r: number, c: number, dark: boolean) => {
		if (r < 0 || c < 0 || r >= size || c >= size) return;
		const idx = r * size + c;
		modules[idx] = dark ? 1 : 0;
		isFunction[idx] = 1;
	};

	const drawFinder = (top: number, left: number) => {
		for (let dr = -1; dr <= 7; dr++) {
			for (let dc = -1; dc <= 7; dc++) {
				const dist = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
				const dark = dist !== 2 && dist !== 4;
				setFn(top + dr, left + dc, dark);
			}
		}
	};
	drawFinder(0, 0);
	drawFinder(0, size - 7);
	drawFinder(size - 7, 0);

	const coords = ALIGNMENT_COORDS[version - 1];
	for (let i = 0; i < coords.length; i++) {
		for (let j = 0; j < coords.length; j++) {
			if ((i === 0 && j === 0) || (i === 0 && j === coords.length - 1) || (i === coords.length - 1 && j === 0)) continue;
			const cr = coords[i];
			const cc = coords[j];
			for (let dr = -2; dr <= 2; dr++) {
				for (let dc = -2; dc <= 2; dc++) {
					setFn(cr + dr, cc + dc, Math.max(Math.abs(dr), Math.abs(dc)) !== 1);
				}
			}
		}
	}

	// Timing patterns
	for (let i = 8; i < size - 8; i++) {
		const dark = i % 2 === 0;
		if (!isFunction[6 * size + i]) setFn(6, i, dark);
		if (!isFunction[i * size + 6]) setFn(i, 6, dark);
	}

	// Dark module
	setFn(4 * version + 9, 8, true);

	// Reserve format info strips
	for (let i = 0; i <= 8; i++) {
		if (!isFunction[8 * size + i]) setFn(8, i, false);
		if (!isFunction[i * size + 8]) setFn(i, 8, false);
	}
	for (let i = 0; i < 8; i++) {
		setFn(8, size - 8 + i, false);
	}
	for (let i = 0; i < 7; i++) {
		setFn(size - 7 + i, 8, false);
	}

	// Version info for V7+
	if (version >= 7) {
		const bits = versionBits(version);
		for (let i = 0; i < 18; i++) {
			const dark = ((bits >>> i) & 1) !== 0;
			const a = Math.floor(i / 3);
			const b = size - 11 + (i % 3);
			setFn(a, b, dark);
			setFn(b, a, dark);
		}
	}

	return { modules, isFunction };
}

function writeFormatInfo(modules: Uint8Array, size: number, ecLevel: QrEcLevel, mask: number): void {
	const bits = formatBits(ecLevel, mask);
	const bit = (i: number) => ((bits >>> i) & 1) as 0 | 1;

	// Copy 1: around top-left finder (bit 14 -> bit 0)
	for (let i = 0; i <= 5; i++) modules[8 * size + i] = bit(14 - i);
	modules[8 * size + 7] = bit(8);
	modules[8 * size + 8] = bit(7);
	modules[7 * size + 8] = bit(6);
	for (let i = 0; i <= 5; i++) modules[(5 - i) * size + 8] = bit(5 - i);

	// Copy 2: bottom-left (bits 14..8) and top-right (bits 7..0)
	for (let i = 0; i < 7; i++) modules[(size - 1 - i) * size + 8] = bit(14 - i);
	for (let i = 0; i < 8; i++) modules[8 * size + (size - 8 + i)] = bit(7 - i);
}

function placeCodewords(modules: Uint8Array, isFunction: Uint8Array, size: number, codewords: Uint8Array): void {
	const totalBits = codewords.length * 8;
	let bitIndex = 0;
	let upward = true;

	for (let right = size - 1; right >= 1; right -= 2) {
		if (right === 6) right = 5;
		for (let step = 0; step < size; step++) {
			const r = upward ? size - 1 - step : step;
			for (let dx = 0; dx < 2; dx++) {
				const c = right - dx;
				const idx = r * size + c;
				if (isFunction[idx]) continue;
				let dark = 0;
				if (bitIndex < totalBits) {
					dark = (codewords[bitIndex >>> 3] >>> (7 - (bitIndex & 7))) & 1;
					bitIndex++;
				}
				modules[idx] = dark;
			}
		}
		upward = !upward;
	}
}

function evaluatePenalty(modules: Uint8Array, size: number): number {
	let penalty = 0;

	// N1: 5+ consecutive same-colored modules in row/col
	for (let r = 0; r < size; r++) {
		let runColor = modules[r * size];
		let runLen = 1;
		for (let c = 1; c < size; c++) {
			const cur = modules[r * size + c];
			if (cur === runColor) {
				runLen++;
				if (runLen === 5) penalty += 3;
				else if (runLen > 5) penalty += 1;
			} else {
				runColor = cur;
				runLen = 1;
			}
		}
	}
	for (let c = 0; c < size; c++) {
		let runColor = modules[c];
		let runLen = 1;
		for (let r = 1; r < size; r++) {
			const cur = modules[r * size + c];
			if (cur === runColor) {
				runLen++;
				if (runLen === 5) penalty += 3;
				else if (runLen > 5) penalty += 1;
			} else {
				runColor = cur;
				runLen = 1;
			}
		}
	}

	// N2: 2x2 blocks of same color
	for (let r = 0; r < size - 1; r++) {
		const row = r * size;
		const nextRow = (r + 1) * size;
		for (let c = 0; c < size - 1; c++) {
			const v = modules[row + c];
			if (v === modules[row + c + 1] && v === modules[nextRow + c] && v === modules[nextRow + c + 1]) {
				penalty += 3;
			}
		}
	}

	// N3: finder-like 1:1:3:1:1 patterns with 4 light modules on either side
	const checkFinderLike = (get: (i: number) => number) => {
		for (let i = 0; i <= size - 11; i++) {
			const a =
				get(i) === 1 &&
				get(i + 1) === 0 &&
				get(i + 2) === 1 &&
				get(i + 3) === 1 &&
				get(i + 4) === 1 &&
				get(i + 5) === 0 &&
				get(i + 6) === 1 &&
				get(i + 7) === 0 &&
				get(i + 8) === 0 &&
				get(i + 9) === 0 &&
				get(i + 10) === 0;
			const b =
				get(i) === 0 &&
				get(i + 1) === 0 &&
				get(i + 2) === 0 &&
				get(i + 3) === 0 &&
				get(i + 4) === 1 &&
				get(i + 5) === 0 &&
				get(i + 6) === 1 &&
				get(i + 7) === 1 &&
				get(i + 8) === 1 &&
				get(i + 9) === 0 &&
				get(i + 10) === 1;
			if (a || b) penalty += 40;
		}
	};
	for (let r = 0; r < size; r++) checkFinderLike(c => modules[r * size + c]);
	for (let c = 0; c < size; c++) checkFinderLike(r => modules[r * size + c]);

	// N4: dark module balance around 50%
	let darkCount = 0;
	for (let i = 0; i < modules.length; i++) darkCount += modules[i];
	const total = size * size;
	const k = Math.floor(Math.abs(darkCount * 20 - total * 10) / total);
	penalty += k * 10;

	return penalty;
}

/**
 * Encodes a UTF-8 string into an ISO/IEC 18004 QR code matrix (Byte mode, Versions 1-20).
 */
export function encodeQr(text: string, ecLevel: QrEcLevel = "M"): QrMatrix {
	const bytes = new TextEncoder().encode(text);
	const version = selectVersion(bytes.length, ecLevel);
	const spec = EC_SPECS[ecLevel][version - 1];
	const size = version * 4 + 17;

	const data = buildDataCodewords(bytes, version, totalDataCodewords(spec));
	const codewords = interleaveCodewords(data, spec);

	const { modules: base, isFunction } = drawFunctionPatterns(version, size);
	placeCodewords(base, isFunction, size, codewords);

	let bestMask = 0;
	let bestPenalty = Number.POSITIVE_INFINITY;
	let bestModules = new Uint8Array(base.length);

	const candidate = new Uint8Array(base.length);
	for (let mask = 0; mask < 8; mask++) {
		candidate.set(base);
		for (let r = 0; r < size; r++) {
			const row = r * size;
			for (let c = 0; c < size; c++) {
				const idx = row + c;
				if (!isFunction[idx] && maskBit(mask, r, c)) {
					candidate[idx] ^= 1;
				}
			}
		}
		writeFormatInfo(candidate, size, ecLevel, mask);
		const penalty = evaluatePenalty(candidate, size);
		if (penalty < bestPenalty) {
			bestPenalty = penalty;
			bestMask = mask;
			bestModules.set(candidate);
		}
	}
	void bestMask;

	const modules = new Array<boolean>(bestModules.length);
	for (let i = 0; i < bestModules.length; i++) modules[i] = bestModules[i] === 1;
	return { version, size, modules };
}

/**
 * Converts a QR matrix into a compact SVG `<path d="...">` string suitable for
 * rendering with `fill="currentColor"` (no raw colors).
 */
export function qrSvgPath(matrix: Pick<QrMatrix, "size" | "modules">, quietZone = 4): QrSvg {
	const margin = Math.max(0, Math.floor(quietZone));
	const { size, modules } = matrix;
	const totalSize = size + margin * 2;
	const commands: string[] = [];

	for (let r = 0; r < size; r++) {
		const row = r * size;
		let c = 0;
		while (c < size) {
			if (!modules[row + c]) {
				c++;
				continue;
			}
			const start = c;
			while (c < size && modules[row + c]) c++;
			const run = c - start;
			commands.push(`M${start + margin} ${r + margin}h${run}v1h-${run}z`);
		}
	}

	return {
		viewBox: `0 0 ${totalSize} ${totalSize}`,
		path: commands.join(""),
		totalSize,
	};
}

/** Level M while the text fits, then level L. Null when not even that holds it; the text is then shown and copied instead. */
export function fittingQrSvg(text: string, quietZone = 4): QrSvg | null {
	for (const level of ["M", "L"] as const) {
		try {
			return qrSvgPath(encodeQr(text, level), quietZone);
		} catch {
			// Too long at this level; try the next one.
		}
	}
	return null;
}
