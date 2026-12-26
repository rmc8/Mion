import { withBase } from '$lib/api/base';

export type SyncKind = 'progress' | 'queue' | 'playlists' | 'inbox' | 'playback' | 'bookmarks' | 'jobs';

type Listener = (kind: SyncKind, payload?: unknown) => void;

const listeners = new Set<Listener>();
let channel: BroadcastChannel | null = null;
let eventSource: EventSource | null = null;

function emit(kind: SyncKind, payload?: unknown) {
	for (const listener of listeners) {
		try {
			listener(kind, payload);
		} catch {
			// ignore listener failures
		}
	}
}

function getChannel(): BroadcastChannel | null {
	if (typeof window === 'undefined' || typeof BroadcastChannel === 'undefined') return null;
	if (!channel) {
		channel = new BroadcastChannel('mion-sync');
		channel.addEventListener('message', (event) => {
			const data = event.data as { kind?: SyncKind; payload?: unknown } | null;
			if (data?.kind) {
				emit(data.kind, data.payload);
				if (data.kind === 'playback') handleRemotePlayback(data.payload);
			}
		});
	}
	return channel;
}

function handleRemotePlayback(payload: unknown) {
	if (!payload || typeof payload !== 'object') return;
	const data = payload as { playing?: boolean; episode_id?: number };
	if (data.playing) {
		window.dispatchEvent(new CustomEvent('mion-remote-playback', { detail: data }));
	}
}

/** Broadcast a change to other tabs and notify local listeners. */
export function broadcastSync(kind: SyncKind, payload?: unknown): void {
	emit(kind, payload);
	getChannel()?.postMessage({ kind, payload });
}

/** Subscribe to sync events from tabs, SSE, and local mutations. */
export function onSync(listener: Listener): () => void {
	listeners.add(listener);
	return () => listeners.delete(listener);
}

/** Connect to the server SSE stream for cross-device invalidation. */
export function startRealtime(): () => void {
	if (typeof window === 'undefined') return () => {};
	getChannel();
	if (!eventSource && typeof EventSource !== 'undefined') {
		eventSource = new EventSource(withBase('/api/v1/sync/events'), { withCredentials: true });
		eventSource.addEventListener('sync', (event) => {
			try {
				const data = JSON.parse((event as MessageEvent).data) as { kind?: SyncKind };
				if (data.kind) emit(data.kind, data);
			} catch {
				// ignore malformed events
			}
		});
	}
	return () => {
		eventSource?.close();
		eventSource = null;
		channel?.close();
		channel = null;
	};
}
