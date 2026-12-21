export type ThemeMode = 'light' | 'dark' | 'system';
export type ThemeAccent = 'neutral' | 'blue' | 'green' | 'purple' | 'orange' | 'rose';

export const THEME_ACCENTS: readonly ThemeAccent[] = [
	'neutral',
	'blue',
	'green',
	'purple',
	'orange',
	'rose'
];

const STORAGE_KEY = 'mion-theme';
const ACCENT_KEY = 'mion-accent';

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

export const themeState = $state<{ mode: ThemeMode; accent: ThemeAccent }>({
	mode: readInitialTheme(),
	accent: readInitialAccent()
});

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
}

if (typeof document !== 'undefined') {
	document.documentElement.dataset.accent = themeState.accent;
}
