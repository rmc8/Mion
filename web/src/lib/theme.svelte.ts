export type ThemeMode = 'light' | 'dark' | 'system';

const STORAGE_KEY = 'mion-theme';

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

export const themeState = $state<{ mode: ThemeMode }>({
	mode: readInitialTheme()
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
