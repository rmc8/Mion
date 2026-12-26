export function averageColor(data: Uint8ClampedArray): string | null {
	let r = 0;
	let g = 0;
	let b = 0;
	let total = 0;
	for (let i = 0; i < data.length; i += 4) {
		const alpha = data[i + 3];
		if (alpha === undefined || alpha < 128) continue;
		const rr = data[i] ?? 0;
		const gg = data[i + 1] ?? 0;
		const bb = data[i + 2] ?? 0;
		const max = Math.max(rr, gg, bb);
		const min = Math.min(rr, gg, bb);
		const weight = 1 + (max - min) / 64;
		r += rr * weight;
		g += gg * weight;
		b += bb * weight;
		total += weight;
	}
	if (total <= 0) return null;
	return `${Math.round(r / total)} ${Math.round(g / total)} ${Math.round(b / total)}`;
}

/** Extracts an "R G B" triples string from a cover image using a tiny downsampled canvas. */
export function extractCoverAccent(imageUrl: string | null | undefined): Promise<string | null> {
	if (!imageUrl || typeof document === 'undefined') return Promise.resolve(null);
	return new Promise((resolve) => {
		const image = new Image();
		image.crossOrigin = 'anonymous';
		image.onload = () => {
			try {
				const canvas = document.createElement('canvas');
				canvas.width = 24;
				canvas.height = 24;
				const context = canvas.getContext('2d', { willReadFrequently: true });
				if (!context) {
					resolve(null);
					return;
				}
				context.drawImage(image, 0, 0, 24, 24);
				resolve(averageColor(context.getImageData(0, 0, 24, 24).data));
			} catch {
				resolve(null);
			}
		};
		image.onerror = () => resolve(null);
		image.src = imageUrl;
	});
}
