const rawBase = (import.meta.env?.BASE_URL ?? '/') as string;

/** Base path without a trailing slash (empty string for root deployment). */
export const BASE_PATH = rawBase.replace(/\/+$/, '');

/** Prefix a root-relative path with the configured base path. */
export function withBase(path: string): string {
	if (!path.startsWith('/')) return path;
	return `${BASE_PATH}${path}`;
}
