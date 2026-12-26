import { describe, expect, it, vi } from 'vitest';
import {
	pushTarget,
	registerPushNotificationHandlers,
	resolveScopedUrl,
	type NotificationClickEventLike,
	type NotificationClickListener,
	type PushEventLike,
	type PushEventListener,
	type PushNotificationScope,
	type PushWindowClient
} from './service-worker-logic';

const SCOPE = 'https://example.com/podcast/';

class FakeScope implements PushNotificationScope {
	pushListener: PushEventListener | null = null;
	clickListener: NotificationClickListener | null = null;
	windows: PushWindowClient[] = [];
	shown: { title: string; options: Record<string, unknown> }[] = [];
	opened: string[] = [];
	navigated: string[] = [];
	focused = 0;
	registration = {
		scope: SCOPE,
		showNotification: (title: string, options: Record<string, unknown>) => {
			this.shown.push({ title, options });
			return Promise.resolve();
		}
	};
	clients = {
		matchAll: async () => this.windows,
		openWindow: async (url: string) => {
			this.opened.push(url);
			return url;
		}
	};

	addEventListener(type: 'push', listener: PushEventListener): void;
	addEventListener(type: 'notificationclick', listener: NotificationClickListener): void;
	addEventListener(
		type: 'push' | 'notificationclick',
		listener: PushEventListener | NotificationClickListener
	): void {
		if (type === 'push') this.pushListener = listener as PushEventListener;
		else this.clickListener = listener as NotificationClickListener;
	}

	windowClient(
		url = SCOPE,
		focused?: boolean
	): PushWindowClient & { navigate: ReturnType<typeof vi.fn>; focus: ReturnType<typeof vi.fn> } {
		const client = {
			url,
			focused,
			navigate: vi.fn(async (url: string) => {
				this.navigated.push(url);
			}),
			focus: vi.fn(async () => {
				this.focused += 1;
			})
		};
		this.windows.push(client);
		return client;
	}
}

function dispatchPush(
	scope: FakeScope,
	data: PushEventLike['data']
): Promise<unknown[]> {
	const pending: Promise<unknown>[] = [];
	scope.pushListener?.({
		data,
		waitUntil: (promise) => pending.push(promise)
	});
	return Promise.all(pending);
}

function dispatchClick(scope: FakeScope, data: unknown): { close: ReturnType<typeof vi.fn>; done: Promise<unknown[]> } {
	const close = vi.fn();
	const pending: Promise<unknown>[] = [];
	const event: NotificationClickEventLike = {
		notification: { close, data },
		waitUntil: (promise) => pending.push(promise)
	};
	scope.clickListener?.(event);
	return { close, done: Promise.all(pending) };
}

describe('pushTarget', () => {
	it('uses an explicit payload URL', () => {
		expect(pushTarget({ url: 'episodes/7?play=1', episode_id: 42 })).toBe('episodes/7?play=1');
	});

	it('falls back to the direct-play URL for the episode id', () => {
		expect(pushTarget({ episode_id: 42 })).toBe('episodes/42?play=1');
	});

	it('returns an empty target when neither url nor episode id is present', () => {
		expect(pushTarget({ title: 'Mion' })).toBe('');
	});
});

describe('resolveScopedUrl', () => {
	it('opens the direct-play episode path under the app scope', () => {
		expect(resolveScopedUrl('episodes/42?play=1', SCOPE)).toBe(
			'https://example.com/podcast/episodes/42?play=1'
		);
	});

	it('falls back to the app scope for an empty target', () => {
		expect(resolveScopedUrl('', SCOPE)).toBe(SCOPE);
	});
});

describe('registerPushNotificationHandlers', () => {
	it('shows a notification with direct-play data for a push payload', async () => {
		const scope = new FakeScope();
		registerPushNotificationHandlers(scope);

		await dispatchPush(scope, {
			json: () => ({ title: 'Push Show', body: 'New episode: First', episode_id: 42 }),
			text: () => ''
		});

		expect(scope.shown).toHaveLength(1);
		expect(scope.shown[0]).toMatchObject({
			title: 'Push Show',
			options: {
				body: 'New episode: First',
				icon: 'https://example.com/podcast/icon-192.png',
				badge: 'https://example.com/podcast/icon-192.png',
				data: { url: 'episodes/42?play=1', episode_id: 42 }
			}
		});
	});

	it('falls back to plain text when the push payload is not JSON', async () => {
		const scope = new FakeScope();
		registerPushNotificationHandlers(scope);

		await dispatchPush(scope, {
			json: () => {
				throw new Error('invalid json');
			},
			text: () => 'plain body'
		});

		expect(scope.shown).toHaveLength(1);
		expect(scope.shown[0]).toMatchObject({
			title: 'Mion',
			options: {
				body: 'plain body',
				data: { url: '', episode_id: null }
			}
		});
	});

	it('focuses an existing window and navigates it to the clicked target', async () => {
		const scope = new FakeScope();
		const client = scope.windowClient();
		registerPushNotificationHandlers(scope);

		const { close, done } = dispatchClick(scope, { url: 'episodes/42?play=1' });
		await done;

		expect(close).toHaveBeenCalledTimes(1);
		expect(client.navigate).toHaveBeenCalledWith('https://example.com/podcast/episodes/42?play=1');
		expect(client.focus).toHaveBeenCalledTimes(1);
		expect(scope.opened).toEqual([]);
	});

	it('opens a new window when no app window is open', async () => {
		const scope = new FakeScope();
		registerPushNotificationHandlers(scope);

		const { done } = dispatchClick(scope, { url: 'episodes/42?play=1' });
		await done;

		expect(scope.opened).toEqual(['https://example.com/podcast/episodes/42?play=1']);
	});

	it('opens the app scope when the notification has no target URL', async () => {
		const scope = new FakeScope();
		registerPushNotificationHandlers(scope);

		const { done } = dispatchClick(scope, null);
		await done;

		expect(scope.opened).toEqual([SCOPE]);
	});
});

describe('registerPushNotificationHandlers mobile click', () => {
	it('skips unrelated origins and opens the app window instead', async () => {
		const scope = new FakeScope();
		scope.windowClient('https://example.com/other');
		registerPushNotificationHandlers(scope);

		const { done } = dispatchClick(scope, { url: 'episodes/42?play=1' });
		await done;

		expect(scope.navigated).toHaveLength(0);
		expect(scope.focused).toBe(0);
		expect(scope.opened).toEqual(['https://example.com/podcast/episodes/42?play=1']);
	});

	it('prefers a focused in-scope window over earlier tabs', async () => {
		const scope = new FakeScope();
		const background = scope.windowClient('https://example.com/podcast/');
		const active = scope.windowClient('https://example.com/podcast/episodes', true);
		registerPushNotificationHandlers(scope);

		const { done } = dispatchClick(scope, { url: 'episodes/7?play=1' });
		await done;

		expect(background.navigate).not.toHaveBeenCalled();
		expect(active.navigate).toHaveBeenCalledWith('https://example.com/podcast/episodes/7?play=1');
		expect(active.focus).toHaveBeenCalled();
	});
});
