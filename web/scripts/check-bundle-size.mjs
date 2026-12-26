import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const root = fileURLToPath(new URL('../build/', import.meta.url));

const LIMITS = {
	initialJs: 184 * 1024,
	initialCss: 32 * 1024,
	// Shared root layout additions (playback errors, shortcut help, diagnostics) add ~2 KiB to initial JS.
	// Lazy locale dictionaries are counted here. Nine additional locales (20 total) add ~35 KiB gzip.
	// Inbox triage, playlist editing, realtime sync, history, favorites, shares, smart playlists,
	// translated strings, history date grouping, queue shuffle, and per-podcast speed add ~38 KiB
	// over the old 400 KiB cap. Episode bookmarks, the /bookmarks page, followed-host filters,
	// player queue editing, diagnostics, trending charts, external players, shortcut help, playback
	// errors, and QR pairing add ~27 KiB. v0.1.14 push preferences/history, followed-host
	// feed, onboarding checklist, and grouped settings add ~13 KiB across lazy locales/assets.
	// v0.1.15 adds sidebar/mobile-nav/backfill strings across 20 lazy locales plus player/layout
	// components (+3 KiB gzip).
	// v0.1.16 adds settings automation/notification translations across all 20 lazy locales
	// (+11 KiB gzip).
	// v0.2.1 adds shadcn-svelte settings/form/empty-state components and settings strings
	// across all 20 lazy locales (+8 KiB gzip).
	totalJs: 584 * 1024
};

function gzipSize(buffer) {
	return gzipSync(buffer, { level: 9 }).length;
}

function collectFiles(dir, ext, files = []) {
	if (!existsSync(dir)) return files;
	for (const entry of readdirSync(dir)) {
		const path = join(dir, entry);
		const stat = statSync(path);
		if (stat.isDirectory()) {
			collectFiles(path, ext, files);
		} else if (path.endsWith(ext)) {
			files.push(path);
		}
	}
	return files;
}

function resolveAsset(href) {
	const marker = '/_app/';
	const index = href.indexOf(marker);
	const path = index >= 0 ? href.slice(index + 1) : href.replace(/^\/+/, '');
	return join(root, path);
}

const html = readFileSync(join(root, 'index.html'), 'utf8');
const initialAssets = new Set();
for (const match of html.matchAll(/(?:href|src)="([^"]+\.(?:js|css))"/g)) {
	const path = resolveAsset(match[1]);
	if (existsSync(path)) initialAssets.add(path);
}

let initialJs = 0;
let initialCss = 0;
for (const path of initialAssets) {
	const size = gzipSize(readFileSync(path));
	if (path.endsWith('.js')) initialJs += size;
	else initialCss += size;
}

let totalJs = 0;
for (const path of collectFiles(join(root, '_app/immutable'), '.js')) {
	totalJs += gzipSize(readFileSync(path));
}

const rows = [
	['initial JS (gzip)', initialJs, LIMITS.initialJs],
	['initial CSS (gzip)', initialCss, LIMITS.initialCss],
	['total JS assets (gzip)', totalJs, LIMITS.totalJs]
];

let failed = false;
for (const [label, actual, limit] of rows) {
	const status = actual <= limit ? 'ok' : 'over budget';
	console.log(`${status}: ${label} ${Math.round(actual / 1024)} KiB / ${Math.round(limit / 1024)} KiB`);
	if (actual > limit) failed = true;
}

if (failed) {
	console.error(`\nFrontend bundle size budget failed (${relative(process.cwd(), root)}).`);
	process.exit(1);
}
