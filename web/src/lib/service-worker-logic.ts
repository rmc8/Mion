export interface PushMessagePayload {
	title?: string;
	body?: string;
	url?: string;
	episode_id?: number;
}

export interface PushEventData {
	json?: () => unknown;
	text?: () => string;
}

export interface PushEventLike {
	data: PushEventData | null;
	waitUntil: (promise: Promise<unknown>) => void;
}

export interface NotificationClickEventLike {
	notification: {
		close: () => void;
		data?: unknown;
	};
	waitUntil: (promise: Promise<unknown>) => void;
}

export interface PushWindowClient {
	focus: () => Promise<unknown>;
	navigate?: (url: string) => Promise<unknown>;
	url: string;
	focused?: boolean;
}

export type PushEventListener = (event: PushEventLike) => void;
export type NotificationClickListener = (event: NotificationClickEventLike) => void;

export interface PushNotificationScope {
	registration: {
		scope: string;
		showNotification: (title: string, options: Record<string, unknown>) => unknown;
	};
	clients: {
		matchAll: (options: {
			type: 'window';
			includeUncontrolled: boolean;
		}) => Promise<PushWindowClient[]>;
		openWindow: (url: string) => Promise<unknown>;
	};
	addEventListener(type: 'push', listener: PushEventListener): void;
	addEventListener(type: 'notificationclick', listener: NotificationClickListener): void;
}

/** Resolves the in-app target for a push notification payload. */
export function pushTarget(payload: PushMessagePayload): string {
	return payload.url || (payload.episode_id ? `episodes/${payload.episode_id}?play=1` : '');
}

/** Resolves a relative notification target against the service worker scope. */
export function resolveScopedUrl(target: string, scope: string): string {
	return target ? new URL(target, scope).href : scope;
}

function parsePushPayload(data: PushEventData | null): PushMessagePayload {
	try {
		const raw: unknown = data?.json?.();
		if (raw && typeof raw === 'object') {
			const payload: PushMessagePayload = {};
			if ('title' in raw && typeof raw.title === 'string') payload.title = raw.title;
			if ('body' in raw && typeof raw.body === 'string') payload.body = raw.body;
			if ('url' in raw && typeof raw.url === 'string') payload.url = raw.url;
			if ('episode_id' in raw && typeof raw.episode_id === 'number') {
				payload.episode_id = raw.episode_id;
			}
			return payload;
		}
	} catch {
		// Fall through to the plain-text payload.
	}
	return { body: data?.text?.() ?? '' };
}

function notificationTarget(data: unknown): string {
	if (data && typeof data === 'object' && 'url' in data && typeof data.url === 'string') {
		return data.url;
	}
	return '';
}

/** Registers the push and notification-click handlers on a service worker scope. */
export function registerPushNotificationHandlers(sw: PushNotificationScope): void {
	sw.addEventListener('push', (event) => {
		const payload = parsePushPayload(event.data);
		const title = payload.title || 'Mion';
		const icon = new URL('icon-192.png', sw.registration.scope).href;
		const target = pushTarget(payload);
		event.waitUntil(
			Promise.resolve(
				sw.registration.showNotification(title, {
					body: payload.body ?? '',
					icon,
					badge: icon,
					data: { url: target, episode_id: payload.episode_id ?? null }
				})
			)
		);
	});

	sw.addEventListener('notificationclick', (event) => {
		event.notification.close();
		const target = notificationTarget(event.notification.data);
		const url = resolveScopedUrl(target, sw.registration.scope);
		event.waitUntil(
			(async () => {
				const windows = await sw.clients.matchAll({ type: 'window', includeUncontrolled: true });
				// Prefer a tab already running this app; leave unrelated tabs alone and open a new window.
				const inScope = windows.filter((client) => client.url.startsWith(sw.registration.scope));
				const existing = inScope.find((client) => client.focused === true) ?? inScope[0];
				if (existing) {
					// Navigating to episodes/{id}?play=1 loads the episode into the player directly.
					await existing.navigate?.(url);
					return existing.focus();
				}
				return sw.clients.openWindow(url);
			})()
		);
	});
}
