export interface QueuedProgressUpdate {
	episode_id: number;
	position: number;
	at: number;
	listened: number;
	duration: number | null;
	finished: boolean;
	speed_saved: number;
}

const DB_NAME = 'mion-offline';
const STORE_NAME = 'progress_queue';
const DB_VERSION = 1;

function openDb(): Promise<IDBDatabase> {
	return new Promise((resolve, reject) => {
		const request = indexedDB.open(DB_NAME, DB_VERSION);
		request.onupgradeneeded = () => {
			const db = request.result;
			if (!db.objectStoreNames.contains(STORE_NAME)) {
				db.createObjectStore(STORE_NAME, { keyPath: 'id', autoIncrement: true });
			}
		};
		request.onsuccess = () => resolve(request.result);
		request.onerror = () => reject(request.error ?? new Error('Failed to open IndexedDB'));
	});
}

export async function enqueueProgressUpdate(update: QueuedProgressUpdate): Promise<void> {
	if (typeof indexedDB === 'undefined') return;
	try {
		const db = await openDb();
		await new Promise<void>((resolve, reject) => {
			const tx = db.transaction(STORE_NAME, 'readwrite');
			tx.objectStore(STORE_NAME).add(update);
			tx.oncomplete = () => resolve();
			tx.onerror = () => reject(tx.error ?? new Error('Failed to enqueue progress update'));
		});
		db.close();
	} catch {
		// ignore storage quota or private-mode errors
	}
}

export async function flushQueuedProgress(
	sendBatch: (updates: QueuedProgressUpdate[]) => Promise<boolean>
): Promise<number> {
	if (typeof indexedDB === 'undefined') return 0;
	if (typeof navigator !== 'undefined' && !navigator.onLine) return 0;

	try {
		const db = await openDb();
		const records = await new Promise<(QueuedProgressUpdate & { id: number })[]>((resolve, reject) => {
			const tx = db.transaction(STORE_NAME, 'readonly');
			const req = tx.objectStore(STORE_NAME).getAll();
			req.onsuccess = () => resolve(req.result as (QueuedProgressUpdate & { id: number })[]);
			req.onerror = () => reject(req.error ?? new Error('Failed to read queued progress updates'));
		});

		if (records.length === 0) {
			db.close();
			return 0;
		}

		const payload: QueuedProgressUpdate[] = records.map(({ id: _id, ...rest }) => rest);
		const ok = await sendBatch(payload);
		if (!ok) {
			db.close();
			return 0;
		}

		const ids = records.map((r) => r.id);
		await new Promise<void>((resolve, reject) => {
			const tx = db.transaction(STORE_NAME, 'readwrite');
			const store = tx.objectStore(STORE_NAME);
			for (const id of ids) {
				store.delete(id);
			}
			tx.oncomplete = () => resolve();
			tx.onerror = () => reject(tx.error ?? new Error('Failed to clear synced progress updates'));
		});
		db.close();
		return records.length;
	} catch {
		return 0;
	}
}
