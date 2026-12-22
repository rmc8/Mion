/** Stable identity key for a Podcasting 2.0 person, matching the backend. */
export function personKey(name: string, href?: string | null): string {
	const trimmedHref = href?.trim();
	if (trimmedHref) {
		return `href:${trimmedHref.replace(/\/+$/, '').toLowerCase()}`;
	}
	return `name:${name.trim().toLowerCase()}`;
}
