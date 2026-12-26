export type ThemeMode = 'light' | 'dark' | 'system';
export type ThemeAccent = 'neutral' | 'rose' | 'orange' | 'yellow' | 'lime' | 'green' | 'teal' | 'blue' | 'indigo' | 'purple' | 'custom';
export type ThemeDensity = 'comfortable' | 'compact';
export type ThemeFont = 'sans' | 'system' | 'serif' | 'mono';
export type ThemeRadius = 'default' | 'rounded' | 'square';
export type ThemeScale = 'small' | 'default' | 'large';

export const THEME_ACCENTS = [
	'neutral',
	'rose',
	'orange',
	'yellow',
	'lime',
	'green',
	'teal',
	'blue',
	'indigo',
	'purple',
	'custom'
] as const satisfies readonly ThemeAccent[];
export const THEME_DENSITIES: readonly ThemeDensity[] = ['comfortable', 'compact'];
export const THEME_FONTS: readonly ThemeFont[] = ['sans', 'system', 'serif', 'mono'];
export const THEME_RADII: readonly ThemeRadius[] = ['default', 'rounded', 'square'];
export const THEME_SCALES: readonly ThemeScale[] = ['small', 'default', 'large'];
export const MAX_THEME_PRESETS = 20;
export const DEFAULT_CUSTOM_ACCENT = '#4f8ef7';

export interface ThemePreset {
	id: string;
	name: string;
	mode: ThemeMode;
	accent: ThemeAccent;
	customColor: string;
	density: ThemeDensity;
	font: ThemeFont;
	radius: ThemeRadius;
	scale: ThemeScale;
}

export function normalizeHex(value: string): string | null {
	const trimmed = value.trim().toLowerCase();
	return /^#[0-9a-f]{6}$/.test(trimmed) ? trimmed : null;
}

export function parseThemeMode(raw: string | null | undefined): ThemeMode {
	return raw === 'light' || raw === 'dark' ? raw : 'system';
}

export function parseDensity(raw: string | null | undefined): ThemeDensity {
	return raw === 'compact' ? 'compact' : 'comfortable';
}

export function parseFont(raw: string | null | undefined): ThemeFont {
	return raw === 'system' || raw === 'serif' || raw === 'mono' ? raw : 'sans';
}

export function parseRadius(raw: string | null | undefined): ThemeRadius {
	return raw === 'rounded' || raw === 'square' ? raw : 'default';
}

export function parseScale(raw: string | null | undefined): ThemeScale {
	return raw === 'small' || raw === 'large' ? raw : 'default';
}

function isMode(value: unknown): value is ThemeMode {
	return value === 'light' || value === 'dark' || value === 'system';
}

export function isThemeAccent(value: unknown): value is ThemeAccent {
	return typeof value === 'string' && THEME_ACCENTS.some((accent) => accent === value);
}

export function parseThemePresets(raw: string | null | undefined): ThemePreset[] {
	if (!raw) return [];
	try {
		const parsed: unknown = JSON.parse(raw);
		if (!Array.isArray(parsed)) return [];
		const seen = new Set<string>();
		const presets: ThemePreset[] = [];
		for (const item of parsed) {
			if (typeof item !== 'object' || item === null) continue;
			const record = item as Record<string, unknown>;
			const id = typeof record.id === 'string' ? record.id.trim() : '';
			const name = typeof record.name === 'string' ? record.name.trim() : '';
			if (!id || !name || seen.has(id)) continue;
			if (!isMode(record.mode) || !isThemeAccent(record.accent)) continue;
			seen.add(id);
			presets.push({
				id,
				name: name.slice(0, 40),
				mode: record.mode,
				accent: record.accent,
				customColor: normalizeHex(String(record.customColor ?? '')) ?? DEFAULT_CUSTOM_ACCENT,
				density: parseDensity(typeof record.density === 'string' ? record.density : null),
				font: parseFont(typeof record.font === 'string' ? record.font : null),
				radius: parseRadius(typeof record.radius === 'string' ? record.radius : null),
				scale: parseScale(typeof record.scale === 'string' ? record.scale : null)
			});
			if (presets.length >= MAX_THEME_PRESETS) break;
		}
		return presets;
	} catch {
		return [];
	}
}

export function serializeThemePresets(presets: ThemePreset[]): string {
	return JSON.stringify(presets.slice(0, MAX_THEME_PRESETS));
}

export function addThemePreset(presets: ThemePreset[], preset: ThemePreset): ThemePreset[] {
	const trimmedName = preset.name.trim().slice(0, 40);
	if (!trimmedName) return presets;
	const next: ThemePreset = { ...preset, name: trimmedName };
	const withoutDuplicateName = presets.filter((item) => item.name !== trimmedName);
	return [next, ...withoutDuplicateName].slice(0, MAX_THEME_PRESETS);
}

export function removeThemePreset(presets: ThemePreset[], id: string): ThemePreset[] {
	return presets.filter((item) => item.id !== id);
}

export function createThemePreset(
	name: string,
	state: {
		mode: ThemeMode;
		accent: ThemeAccent;
		customColor: string;
		density: ThemeDensity;
		font: ThemeFont;
		radius: ThemeRadius;
		scale: ThemeScale;
	},
	id: string
): ThemePreset {
	return {
		id,
		name: name.trim().slice(0, 40),
		mode: state.mode,
		accent: state.accent,
		customColor: normalizeHex(state.customColor) ?? DEFAULT_CUSTOM_ACCENT,
		density: state.density,
		font: state.font,
		radius: state.radius,
		scale: state.scale
	};
}
