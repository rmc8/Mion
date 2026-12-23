import { apiRequest } from '$lib/api/client.svelte';

interface PushConfig {
	public_key: string;
}

export const pushState = $state<{
	supported: boolean;
	permission: NotificationPermission | 'unsupported';
	subscribed: boolean;
	loading: boolean;
}>({ supported: false, permission: 'unsupported', subscribed: false, loading: false });

function urlBase64ToUint8Array(base64: string): Uint8Array<ArrayBuffer> {
	const padding = '='.repeat((4 - (base64.length % 4)) % 4);
	const normalized = (base64 + padding).replace(/-/g, '+').replace(/_/g, '/');
	const raw = atob(normalized);
	const output = new Uint8Array(new ArrayBuffer(raw.length));
	for (let index = 0; index < raw.length; index += 1) {
		output[index] = raw.charCodeAt(index);
	}
	return output;
}

function encodeKey(buffer: ArrayBuffer | null): string {
	if (!buffer) throw new Error('Missing push subscription key');
	let binary = '';
	for (const byte of new Uint8Array(buffer)) {
		binary += String.fromCharCode(byte);
	}
	return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export async function initPush(): Promise<void> {
	pushState.loading = true;
	try {
		if (
			typeof window === 'undefined' ||
			!('serviceWorker' in navigator) ||
			!('PushManager' in window) ||
			!('Notification' in window)
		) {
			pushState.supported = false;
			return;
		}
		pushState.supported = true;
		pushState.permission = Notification.permission;
		const registration = await navigator.serviceWorker.ready;
		const subscription = await registration.pushManager.getSubscription();
		pushState.subscribed = subscription !== null;
	} catch {
		pushState.supported = false;
	} finally {
		pushState.loading = false;
	}
}

export async function enablePush(): Promise<boolean> {
	if (!pushState.supported) return false;
	pushState.loading = true;
	try {
		const permission = await Notification.requestPermission();
		pushState.permission = permission;
		if (permission !== 'granted') return false;
		const config = await apiRequest<PushConfig>('/api/v1/push/config');
		const registration = await navigator.serviceWorker.ready;
		const existing = await registration.pushManager.getSubscription();
		const subscription =
			existing ??
			(await registration.pushManager.subscribe({
				userVisibleOnly: true,
				applicationServerKey: urlBase64ToUint8Array(config.public_key)
			}));
		await apiRequest('/api/v1/push/subscriptions', {
			method: 'POST',
			body: JSON.stringify({
				endpoint: subscription.endpoint,
				keys: {
					p256dh: encodeKey(subscription.getKey('p256dh')),
					auth: encodeKey(subscription.getKey('auth'))
				}
			})
		});
		pushState.subscribed = true;
		return true;
	} catch {
		return false;
	} finally {
		pushState.loading = false;
	}
}

export async function disablePush(): Promise<void> {
	if (!pushState.supported) return;
	pushState.loading = true;
	try {
		const registration = await navigator.serviceWorker.ready;
		const subscription = await registration.pushManager.getSubscription();
		if (subscription) {
			try {
				await apiRequest('/api/v1/push/unsubscribe', {
					method: 'POST',
					body: JSON.stringify({ endpoint: subscription.endpoint })
				});
			} catch {
				// still remove the browser subscription
			}
			await subscription.unsubscribe();
		}
		pushState.subscribed = false;
	} catch {
		// ignore transient failures
	} finally {
		pushState.loading = false;
	}
}

export async function sendTestPush(): Promise<number | null> {
	try {
		const result = await apiRequest<{ sent: number; failed: number }>('/api/v1/push/test', {
			method: 'POST'
		});
		return result.sent;
	} catch {
		return null;
	}
}
