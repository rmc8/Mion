export type ThemeMode = 'light' | 'dark' | 'system';
export type ThemeAccent = 'neutral' | 'blue' | 'green' | 'purple' | 'orange' | 'rose' | 'custom';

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
const DEFAULT_CUSTOM_ACCENT = '#4f8ef7';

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

function normalizeHex(value: string): string | null {
	const trimmed = value.trim().toLowerCase();
	return /^#[0-9a-f]{6}$/.test(trimmed) ? trimmed : null;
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

function contrastForeground(hex: string): string {
	const r = Number.parseInt(hex.slice(1, 3), 16) / 255;
	const g = Number.parseInt(hex.slice(3, 5), 16) / 255;
	const b = Number.parseInt(hex.slice(5, 7), 16) / 255;
	const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
	return luminance > 0.6 ? '#0a0a0a' : '#fafafa';
}

export const themeState = $state<{ mode: ThemeMode; accent: ThemeAccent; customColor: string }>({
	mode: readInitialTheme(),
	accent: readInitialAccent(),
	customColor: readInitialCustomAccent()
});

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

if (typeof document !== 'undefined') {
	document.documentElement.dataset.accent = themeState.accent;
	if (themeState.accent === 'custom') {
		applyCustomProperties(themeState.customColor);
	}
}
