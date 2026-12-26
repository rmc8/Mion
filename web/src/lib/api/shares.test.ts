import { beforeEach, describe, expect, it, vi } from 'vitest';
import { apiRequest } from './client.svelte';
import { ensureActiveShare, isActiveShare } from './shares';
import type { EpisodeShare } from './types/library';

vi.mock('./client.svelte', () => ({ apiRequest: vi.fn() }));

const mockedApiRequest = vi.mocked(apiRequest);

function share(overrides: Partial<EpisodeShare> = {}): EpisodeShare {
	return {
		id: 1,
		episode_id: 42,
		token: 'token',
		share_path: '/share/token',
		expires_at: null,
		...overrides
	};
}

describe('isActiveShare', () => {
	it('treats non-expiring and future shares as active', () => {
		expect(isActiveShare(share({ expires_at: null }))).toBe(true);
		expect(isActiveShare(share({ expires_at: 4_102_444_800 }))).toBe(true);
	});

	it('treats expired shares as inactive', () => {
		expect(isActiveShare(share({ expires_at: 1 }))).toBe(false);
	});
});

describe('ensureActiveShare', () => {
	beforeEach(() => {
		mockedApiRequest.mockReset();
	});

	it('reuses an existing active share without creating a new one', async () => {
		const active = share({ id: 2, token: 'active', share_path: '/share/active' });
		mockedApiRequest.mockResolvedValueOnce([share({ id: 1, expires_at: 1 }), active]);

		await expect(ensureActiveShare(42)).resolves.toEqual(active);
		expect(mockedApiRequest).toHaveBeenCalledTimes(1);
		expect(mockedApiRequest).toHaveBeenCalledWith('/api/v1/episodes/42/shares');
	});

	it('creates a share when no active share exists', async () => {
		const created = share({ id: 3, token: 'new', share_path: '/share/new' });
		mockedApiRequest
			.mockResolvedValueOnce([share({ id: 1, expires_at: 1 })])
			.mockResolvedValueOnce(created);

		await expect(ensureActiveShare(42)).resolves.toEqual(created);
		expect(mockedApiRequest).toHaveBeenNthCalledWith(2, '/api/v1/episodes/42/shares', {
			method: 'POST',
			body: JSON.stringify({})
		});
	});

	it('creates a share when loading existing shares fails', async () => {
		const created = share({ id: 4, token: 'recovered' });
		mockedApiRequest.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(created);

		await expect(ensureActiveShare(42)).resolves.toEqual(created);
	});
});
