import {
	addThemePreset,
	createThemePreset,
	DEFAULT_CUSTOM_ACCENT,
	normalizeHex,
	parseDensity,
	parseThemePresets,
	removeThemePreset,
	serializeThemePresets,
	type ThemeAccent,
	type ThemeDensity,
	type ThemeMode,
	type ThemePreset
} from './theme-logic';

export type { ThemeAccent, ThemeDensity, ThemeMode, ThemePreset };
export { THEME_DENSITIES } from './theme-logic';

export const THEME_ACCENTS: readonly ThemeAccent[] = [
	'neutral',
	'blue',
	'green',
	'purple',
	'orange',
	'rose',
	'custom'
];

const STORAGE_KEY = 'mion-theme';
const ACCENT_KEY = 'mion-accent';
const CUSTOM_ACCENT_KEY = 'mion-accent-custom';
const DENSITY_KEY = 'mion-density';
const PRESETS_KEY = 'mion-theme-presets';

function readInitialTheme(): ThemeMode {
	if (typeof window === 'undefined') return 'system';
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (saved === 'light' || saved === 'dark' || saved === 'system') return saved;
	} catch {
		// ignore storage errors
	}
	return 'system';
}

function readInitialAccent(): ThemeAccent {
	if (typeof window === 'undefined') return 'neutral';
	try {
		const saved = localStorage.getItem(ACCENT_KEY);
		if (saved && (THEME_ACCENTS as readonly string[]).includes(saved)) {
			return saved as ThemeAccent;
		}
	} catch {
		// ignore storage errors
	}
	return 'neutral';
}

function readInitialCustomAccent(): string {
	if (typeof window === 'undefined') return DEFAULT_CUSTOM_ACCENT;
	try {
		return normalizeHex(localStorage.getItem(CUSTOM_ACCENT_KEY) ?? '') ?? DEFAULT_CUSTOM_ACCENT;
	} catch {
		return DEFAULT_CUSTOM_ACCENT;
	}
}

function readInitialDensity(): ThemeDensity {
	if (typeof window === 'undefined') return 'comfortable';
	try {
		return parseDensity(localStorage.getItem(DENSITY_KEY));
	} catch {
		return 'comfortable';
	}
}

function readInitialPresets(): ThemePreset[] {
	if (typeof window === 'undefined') return [];
	try {
		return parseThemePresets(localStorage.getItem(PRESETS_KEY));
	} catch {
		return [];
	}
}

function contrastForeground(hex: string): string {
	const r = Number.parseInt(hex.slice(1, 3), 16) / 255;
	const g = Number.parseInt(hex.slice(3, 5), 16) / 255;
	const b = Number.parseInt(hex.slice(5, 7), 16) / 255;
	const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
	return luminance > 0.6 ? '#0a0a0a' : '#fafafa';
}

export const themeState = $state<{
	mode: ThemeMode;
	accent: ThemeAccent;
	customColor: string;
	density: ThemeDensity;
}>({
	mode: readInitialTheme(),
	accent: readInitialAccent(),
	customColor: readInitialCustomAccent(),
	density: readInitialDensity()
});

export const themePresets = $state<ThemePreset[]>(readInitialPresets());

function applyCustomProperties(color: string) {
	const root = document.documentElement;
	root.style.setProperty('--primary', color);
	root.style.setProperty('--primary-foreground', contrastForeground(color));
	root.style.setProperty('--ring', color);
}

function clearCustomProperties() {
	const root = document.documentElement;
	root.style.removeProperty('--primary');
	root.style.removeProperty('--primary-foreground');
	root.style.removeProperty('--ring');
}

function persistPresets(next: ThemePreset[]) {
	themePresets.splice(0, themePresets.length, ...next);
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(PRESETS_KEY, serializeThemePresets(next));
	} catch {
		// ignore storage errors
	}
}

export function applyTheme(mode: ThemeMode) {
	themeState.mode = mode;
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(STORAGE_KEY, mode);
	} catch {
		// ignore storage errors
	}
	const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
	const isDark = mode === 'dark' || (mode === 'system' && prefersDark);
	document.documentElement.classList.toggle('dark', isDark);
}

export function applyAccent(accent: ThemeAccent) {
	themeState.accent = accent;
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(ACCENT_KEY, accent);
	} catch {
		// ignore storage errors
	}
	document.documentElement.dataset.accent = accent;
	if (accent === 'custom') {
		applyCustomProperties(themeState.customColor);
	} else {
		clearCustomProperties();
	}
}

export function applyCustomAccent(color: string) {
	const normalized = normalizeHex(color);
	if (!normalized) return;
	themeState.customColor = normalized;
	themeState.accent = 'custom';
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(ACCENT_KEY, 'custom');
		localStorage.setItem(CUSTOM_ACCENT_KEY, normalized);
	} catch {
		// ignore storage errors
	}
	document.documentElement.dataset.accent = 'custom';
	applyCustomProperties(normalized);
}

export function applyDensity(density: ThemeDensity) {
	themeState.density = density;
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(DENSITY_KEY, density);
	} catch {
		// ignore storage errors
	}
	document.documentElement.dataset.density = density;
}

export function saveThemePreset(name: string): ThemePreset | null {
	const trimmed = name.trim();
	if (!trimmed) return null;
	const id =
		typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
			? crypto.randomUUID()
			: `preset-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
	const preset = createThemePreset(trimmed, themeState, id);
	persistPresets(addThemePreset(themePresets, preset));
	return preset;
}

export function applyThemePreset(id: string): boolean {
	const preset = themePresets.find((item) => item.id === id);
	if (!preset) return false;
	applyTheme(preset.mode);
	applyDensity(preset.density);
	if (preset.accent === 'custom') {
		applyCustomAccent(preset.customColor);
	} else {
		applyAccent(preset.accent);
	}
	return true;
}

export function deleteThemePreset(id: string) {
	persistPresets(removeThemePreset(themePresets, id));
}

if (typeof document !== 'undefined') {
	document.documentElement.dataset.accent = themeState.accent;
	document.documentElement.dataset.density = themeState.density;
	if (themeState.accent === 'custom') {
		applyCustomProperties(themeState.customColor);
	}
}
