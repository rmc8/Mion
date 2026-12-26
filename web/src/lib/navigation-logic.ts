/** Compares a pathname against a base-aware nav target. */
export function isNavActive(pathname: string, target: string): boolean {
	if (target === '/') return pathname === '/' || pathname === '/';
	return pathname === target || pathname.startsWith(`${target}/`);
}
