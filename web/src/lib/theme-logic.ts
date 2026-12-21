export type ThemeMode = 'light' | 'dark' | 'system';
export type ThemeAccent = 'neutral' | 'blue' | 'green' | 'purple' | 'orange' | 'rose' | 'custom';
export type ThemeDensity = 'comfortable' | 'compact';

export const THEME_DENSITIES: readonly ThemeDensity[] = ['comfortable', 'compact'];
export const MAX_THEME_PRESETS = 20;
export const DEFAULT_CUSTOM_ACCENT = '#4f8ef7';

export interface ThemePreset {
	id: string;
	name: string;
	mode: ThemeMode;
	accent: ThemeAccent;
	customColor: string;
	density: ThemeDensity;
}

export function normalizeHex(value: string): string | null {
	const trimmed = value.trim().toLowerCase();
	return /^#[0-9a-f]{6}$/.test(trimmed) ? trimmed : null;
}

export function parseDensity(raw: string | null | undefined): ThemeDensity {
	return raw === 'compact' ? 'compact' : 'comfortable';
}

function isMode(value: unknown): value is ThemeMode {
	return value === 'light' || value === 'dark' || value === 'system';
}

function isAccent(value: unknown): value is ThemeAccent {
	return ['neutral', 'blue', 'green', 'purple', 'orange', 'rose', 'custom'].includes(value as string);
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
			if (!isMode(record.mode) || !isAccent(record.accent)) continue;
			seen.add(id);
			presets.push({
				id,
				name: name.slice(0, 40),
				mode: record.mode,
				accent: record.accent,
				customColor: normalizeHex(String(record.customColor ?? '')) ?? DEFAULT_CUSTOM_ACCENT,
				density: parseDensity(typeof record.density === 'string' ? record.density : null)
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
	state: { mode: ThemeMode; accent: ThemeAccent; customColor: string; density: ThemeDensity },
	id: string
): ThemePreset {
	return {
		id,
		name: name.trim().slice(0, 40),
		mode: state.mode,
		accent: state.accent,
		customColor: normalizeHex(state.customColor) ?? DEFAULT_CUSTOM_ACCENT,
		density: state.density
	};
}
