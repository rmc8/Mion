import { ensureLocale, i18n } from '$lib/i18n/index.svelte';
import { SESSION_TOKEN, setAuthToken } from '$lib/api/client.svelte';

export const ssr = false;
export const prerender = false;

export async function load(): Promise<Record<string, never>> {
	await ensureLocale(i18n.locale);
	if (typeof window !== 'undefined') {
		if (window.location.hash.startsWith('#oidc_token=') || window.location.hash.startsWith('#oidc_error=')) {
			if (window.location.hash.startsWith('#oidc_token=')) {
				setAuthToken(SESSION_TOKEN);
			}
			history.replaceState(null, '', window.location.pathname + window.location.search);
		}
	}
	return {};
}
