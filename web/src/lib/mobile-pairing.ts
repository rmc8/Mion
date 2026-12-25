import qrcode from 'qrcode-generator';

/** Builds the `mion://pair` payload that MionMobile's QR scanner consumes. */
export function buildMobilePairingUrl(serverUrl: string, apiKey: string): string {
	const baseUrl = serverUrl.trim().replace(/\/+$/, '');
	const key = apiKey.trim();
	return `mion://pair?url=${encodeURIComponent(baseUrl)}&api_key=${encodeURIComponent(key)}`;
}

/** Resolves the externally reachable server URL from the web origin and deployment base path. */
export function pairingServerUrl(origin: string, basePath: string): string {
	return `${origin.replace(/\/+$/, '')}${basePath.replace(/\/+$/, '')}`;
}

/** Renders a QR code as an SVG data URL so it can be shown with a plain `<img>` tag. */
export function createQrDataUrl(payload: string): string {
	const qr = qrcode(0, 'M');
	qr.addData(payload);
	qr.make();
	const svg = qr.createSvgTag({ cellSize: 4, margin: 4, scalable: true });
	return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}
