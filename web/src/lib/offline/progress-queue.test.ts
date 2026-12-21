import { describe, expect, it, vi } from 'vitest';
import { enqueueProgressUpdate, flushQueuedProgress, type QueuedProgressUpdate } from './progress-queue';

const sampleUpdate: QueuedProgressUpdate = {
	episode_id: 1,
	position: 42,
	at: 1_700_000_000,
	listened: 42,
	duration: 600,
	finished: false,
	speed_saved: 0
};

describe('progress queue without IndexedDB', () => {
	it('silently ignores enqueue requests', async () => {
		await expect(enqueueProgressUpdate(sampleUpdate)).resolves.toBeUndefined();
	});

	it('returns 0 from flush without calling sendBatch', async () => {
		const sendBatch = vi.fn(async () => true);
		await expect(flushQueuedProgress(sendBatch)).resolves.toBe(0);
		expect(sendBatch).not.toHaveBeenCalled();
	});
});
