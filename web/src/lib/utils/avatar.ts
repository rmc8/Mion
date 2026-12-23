export async function resizeAvatar(file: File): Promise<string> {
	const allowed = ['image/png', 'image/jpeg', 'image/webp', 'image/gif'];
	if (!allowed.includes(file.type) || file.size > 5 * 1024 * 1024) {
		throw new Error('invalid avatar');
	}
	const bitmap = await createImageBitmap(file);
	try {
		const size = 192;
		const canvas = document.createElement('canvas');
		canvas.width = size;
		canvas.height = size;
		const ctx = canvas.getContext('2d');
		if (!ctx) throw new Error('canvas unavailable');
		const scale = Math.max(size / bitmap.width, size / bitmap.height);
		const width = bitmap.width * scale;
		const height = bitmap.height * scale;
		ctx.drawImage(bitmap, (size - width) / 2, (size - height) / 2, width, height);
		let dataUrl = canvas.toDataURL('image/webp', 0.85);
		if (!dataUrl.startsWith('data:image/webp')) dataUrl = canvas.toDataURL('image/png');
		if (dataUrl.length > 400_000) dataUrl = canvas.toDataURL('image/jpeg', 0.7);
		if (dataUrl.length > 400_000) throw new Error('avatar too large');
		return dataUrl;
	} finally {
		bitmap.close();
	}
}
