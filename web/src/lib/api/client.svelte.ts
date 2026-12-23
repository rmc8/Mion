import { withBase } from './base';
import type { User } from './types/user';

export * from './types/user';
export * from './types/podcast';
export * from './types/episode';
export * from './types/library';

const TOKEN_STORAGE_KEY = 'mion-api-key';
export const SESSION_TOKEN = 'session';

export function usesApiKeyHeader(token: string | null): token is string {
	return Boolean(token && token !== SESSION_TOKEN);
}

export class ApiClientError extends Error {
	constructor(
		public readonly status: number,
		public readonly code: string,
		message: string
	) {
		super(message);
	}
}

export const authStore = $state<{ token: string | null; user: User | null }>({
	token: typeof window !== 'undefined' ? localStorage.getItem(TOKEN_STORAGE_KEY) : null,
	user: null
});

export function setAuthToken(token: string | null, user: User | null = null) {
	authStore.token = token;
	authStore.user = user;
	if (typeof window === 'undefined') return;
	try {
		if (token) localStorage.setItem(TOKEN_STORAGE_KEY, token);
		else localStorage.removeItem(TOKEN_STORAGE_KEY);
	} catch {
		// ignore storage errors
	}
}

export async function apiRequest<T>(path: string, init: RequestInit = {}): Promise<T> {
	const headers = new Headers(init.headers);
	if (init.body && !(init.body instanceof FormData) && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}
	if (usesApiKeyHeader(authStore.token)) {
		headers.set('X-API-Key', authStore.token);
	}

	const res = await fetch(withBase(path), { ...init, headers });
	if (!res.ok) {
		let code = res.status === 401 ? 'UNAUTHORIZED' : 'NETWORK_ERROR';
		let message = `HTTP ${res.status}`;
		try {
			const body = await res.json();
			if (typeof body.error_code === 'string') code = body.error_code;
			if (typeof body.message === 'string') message = body.message;
		} catch {
			// ignore non-json errors
		}
		throw new ApiClientError(res.status, code, message);
	}

	if (res.status === 204) {
		return undefined as T;
	}
	return (await res.json()) as T;
}

export async function apiRequestWithTotal<T>(
	path: string,
	init: RequestInit = {}
): Promise<{ data: T; total: number }> {
	const headers = new Headers(init.headers);
	if (init.body && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}
	if (usesApiKeyHeader(authStore.token)) {
		headers.set('X-API-Key', authStore.token);
	}

	const res = await fetch(withBase(path), { ...init, headers });
	if (!res.ok) {
		let code = res.status === 401 ? 'UNAUTHORIZED' : 'NETWORK_ERROR';
		let message = `HTTP ${res.status}`;
		try {
			const body = await res.json();
			if (typeof body.error_code === 'string') code = body.error_code;
			if (typeof body.message === 'string') message = body.message;
		} catch {
			// ignore non-json errors
		}
		throw new ApiClientError(res.status, code, message);
	}

	const data = (await res.json()) as T;
	const rawTotal = res.headers.get('X-Total-Count');
	const parsed = rawTotal !== null ? Number(rawTotal) : NaN;
	const total = Number.isFinite(parsed) && parsed >= 0 ? parsed : Array.isArray(data) ? data.length : 0;
	return { data, total };
}
