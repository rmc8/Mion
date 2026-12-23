import createClient from 'openapi-fetch';

import type { paths } from './schema';
import { withBase } from './base';
import { authStore, usesApiKeyHeader } from './client.svelte';

/**
 * Typed API client generated from backend/openapi.json.
 * Auth headers and base path are applied via middleware so callers only pass typed paths.
 */
export const typedApi = createClient<paths>({
	baseUrl: withBase('/api/v1')
});

typedApi.use({
	onRequest({ request }) {
		if (usesApiKeyHeader(authStore.token)) {
			request.headers.set('X-API-Key', authStore.token);
		}
		return request;
	}
});
