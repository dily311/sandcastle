// Four equal rows. The example's seated pose spans two columns in the last row.
export async function sliceSheet(file: File) {
	if (file.size > 12 * 1024 * 1024) throw { code: "SHIMEJI_DECODE_BUDGET_EXCEEDED" };
	const bitmap = await createImageBitmap(file);
	try {
		const { width, height } = bitmap;
		if (width < 4 || height < 4 || width * height > 33554432) throw { code: "SHIMEJI_INVALID_ASSET" };
		const canvas = document.createElement("canvas");
		const pen = canvas.getContext("2d", { willReadFrequently: true });
		if (!pen) throw { code: "SHIMEJI_INVALID_ASSET" };
		const scale = Math.min(1, 2048 / width, 2560 / height);
		const rows: Blob[][] = [];
		for (let row = 0; row < 4; row++) {
			const frames: Blob[] = [];
			const top = Math.round(height * row / 4);
			const h = Math.round(height * (row + 1) / 4) - top;
			for (let col = 0; col < 4; col++) {
				const left = Math.round(width * col / 4);
				let end = Math.round(width * (col + 1) / 4);
				if (row === 3 && col === 2) {
					// Join the pair only if artwork actually crosses the seam.
					canvas.width = 2;
					canvas.height = h;
					pen.drawImage(bitmap, end - 1, top, 2, h, 0, 0, 2, h);
					const seam = pen.getImageData(0, 0, 2, h).data;
					let joined = 0;
					for (let i = 3; i < seam.length; i += 8) if (seam[i] && seam[i + 4]) joined++;
					if (joined > h / 8) { col++; end = width; }
				}
				canvas.width = Math.max(1, Math.floor((end - left) * scale));
				canvas.height = Math.max(1, Math.floor(h * scale));
				pen.drawImage(bitmap, left, top, end - left, h, 0, 0, canvas.width, canvas.height);
				const pixels = pen.getImageData(0, 0, canvas.width, canvas.height).data;
				if (!pixels.some((alpha, i) => i % 4 === 3 && alpha > 0)) continue;
				const png = await new Promise<Blob | null>(done => canvas.toBlob(done, "image/png"));
				if (!png) throw { code: "SHIMEJI_INVALID_ASSET" };
				frames.push(png);
			}
			rows.push(frames);
		}
		return rows;
	} finally { bitmap.close(); }
}
