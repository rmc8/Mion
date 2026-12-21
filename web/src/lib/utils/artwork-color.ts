/**
 * Extracts a muted dominant RGB triplet (e.g. "92, 108, 128") from an artwork URL
 * using a tiny offscreen canvas. Returns null cleanly if CORS prevents pixel reads.
 */
const colorCache = new Map<string, string | null>();

export function extractArtworkTint(url: string | null | undefined): Promise<string | null> {
	if (!url || typeof document === 'undefined') return Promise.resolve(null);
	if (colorCache.has(url)) {
		return Promise.resolve(colorCache.get(url) ?? null);
	}

	return new Promise((resolve) => {
		const img = new Image();
		img.crossOrigin = 'anonymous';
		img.onload = () => {
			try {
				const size = 16;
				const canvas = document.createElement('canvas');
				canvas.width = size;
				canvas.height = size;
				const ctx = canvas.getContext('2d');
				if (!ctx) {
					colorCache.set(url, null);
					resolve(null);
					return;
				}
				ctx.drawImage(img, 0, 0, size, size);
				const data = ctx.getImageData(0, 0, size, size).data;

				let r = 0;
				let g = 0;
				let b = 0;
				let count = 0;
				for (let i = 0; i < data.length; i += 4) {
					const alpha = data[i + 3];
					if (alpha < 128) continue;
					const pr = data[i];
					const pg = data[i + 1];
					const pb = data[i + 2];
					const lum = 0.2126 * pr + 0.7152 * pg + 0.0722 * pb;
					// Ignore near-pure black/white pixels so the tint stays softly chromatic.
					if (lum < 24 || lum > 235) continue;
					r += pr;
					g += pg;
					b += pb;
					count += 1;
				}

				if (count === 0) {
					colorCache.set(url, null);
					resolve(null);
					return;
				}
				const tint = `${Math.round(r / count)}, ${Math.round(g / count)}, ${Math.round(b / count)}`;
				colorCache.set(url, tint);
				resolve(tint);
			} catch {
				colorCache.set(url, null);
				resolve(null);
			}
		};
		img.onerror = () => {
			colorCache.set(url, null);
			resolve(null);
		};
		img.src = url;
	});
}
