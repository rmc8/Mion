import { apiRequest, type CastSessionResponse, type Episode } from '$lib/api/client.svelte';
import {
	flushProgress,
	pauseLocalAudio,
	player,
	registerCastController,
	setCasting
} from '$lib/stores/player.svelte';
import { castMetadataPayload, isCastBrowserSupported } from './cast-logic';

type AnyCast = Record<string, any>;

export const castState = $state<{
	loading: boolean;
	connected: boolean;
	deviceName: string | null;
}>({
	loading: false,
	connected: false,
	deviceName: null
});

let sdkPromise: Promise<void> | null = null;
let castContext: AnyCast | null = null;
let remotePlayer: AnyCast | null = null;
let remoteController: AnyCast | null = null;
let controllerRegistered = false;
let contextListenersAttached = false;
let flushTimer: ReturnType<typeof setInterval> | null = null;

export function castAvailable(): boolean {
	return typeof navigator !== 'undefined' && isCastBrowserSupported(navigator.userAgent);
}

function loadCastSdk(): Promise<void> {
	if (sdkPromise) return sdkPromise;
	sdkPromise = new Promise<void>((resolve, reject) => {
		const w = window as unknown as {
			cast?: AnyCast;
			__onGCastApiAvailable?: (available: boolean) => void;
		};
		if (w.cast?.framework) {
			resolve();
			return;
		}
		const timeout = setTimeout(() => reject(new Error('timeout')), 8000);
		w.__onGCastApiAvailable = (available: boolean) => {
			clearTimeout(timeout);
			if (available && w.cast?.framework) resolve();
			else reject(new Error('unavailable'));
		};
		const script = document.createElement('script');
		script.src = 'https://www.gstatic.com/cv/js/sender/v1/cast_sender.js?loadCastFramework=1';
		script.async = true;
		script.onerror = () => {
			clearTimeout(timeout);
			reject(new Error('script'));
		};
		document.head.appendChild(script);
	}).catch((error) => {
		sdkPromise = null;
		throw error;
	});
	return sdkPromise;
}

function stopFlushTimer() {
	if (flushTimer !== null) {
		clearInterval(flushTimer);
		flushTimer = null;
	}
}

function startFlushTimer() {
	stopFlushTimer();
	flushTimer = setInterval(() => {
		if (player.casting) {
			void flushProgress(false);
		}
	}, 15000);
}

function syncFromRemote() {
	if (!player.casting || !remotePlayer) return;
	if (remotePlayer.isMediaLoaded) {
		player.playing = !remotePlayer.isPaused;
		if (Number.isFinite(remotePlayer.currentTime)) {
			player.position = remotePlayer.currentTime;
		}
		if (Number.isFinite(remotePlayer.duration) && remotePlayer.duration > 0) {
			player.duration = remotePlayer.duration;
		}
	}
}

function finishCastLocally() {
	if (!player.casting) return;
	setCasting(false);
	player.playing = false;
	castState.connected = false;
	castState.deviceName = null;
	stopFlushTimer();
	void flushProgress(false);
}

function getChromeCast(): AnyCast | null {
	const w = window as unknown as { chrome?: { cast?: AnyCast } };
	return w.chrome?.cast ?? null;
}

function setupCastContext(cast: AnyCast, chromeCast: AnyCast) {
	if (castContext) return;
	castContext = cast.framework.CastContext.getInstance();
	castContext?.setOptions({
		receiverApplicationId: chromeCast.media.DEFAULT_MEDIA_RECEIVER_APP_ID,
		autoJoinPolicy: chromeCast.AutoJoinPolicy.ORIGIN_SCOPED
	});
}

function attachContextListeners(cast: AnyCast) {
	if (contextListenersAttached || !castContext) return;
	contextListenersAttached = true;
	const onSessionState = () => {
		const session = castContext?.getCurrentSession();
		castState.connected = Boolean(session);
		castState.deviceName = session?.getCastDevice()?.friendlyName ?? null;
		if (!session && player.casting) {
			finishCastLocally();
		}
	};
	castContext.addEventListener(cast.framework.CastContextEventType.CAST_STATE_CHANGED, onSessionState);
	castContext.addEventListener(cast.framework.CastContextEventType.SESSION_STATE_CHANGED, onSessionState);
}

function setupRemotePlayer(cast: AnyCast) {
	if (remoteController) return;
	remotePlayer = new cast.framework.RemotePlayer();
	remoteController = new cast.framework.RemotePlayerController(remotePlayer);
	const controller = remoteController;
	if (!controller) return;
	const eventType = cast.framework.RemotePlayerEventType;
	const events = [
		eventType.CURRENT_TIME_CHANGED,
		eventType.IS_PAUSED_CHANGED,
		eventType.DURATION_CHANGED,
		eventType.IS_MEDIA_LOADED_CHANGED
	];
	for (const eventName of events) {
		if (eventName) {
			try {
				controller.addEventListener(eventName, syncFromRemote);
			} catch {
				// ignore unsupported event names across SDK versions
			}
		}
	}
}

function ensureController() {
	if (controllerRegistered) return;
	controllerRegistered = true;
	registerCastController({
		play: () => {
			if (remotePlayer && remoteController && remotePlayer.isPaused) remoteController.playOrPause();
		},
		pause: () => {
			if (remotePlayer && remoteController && !remotePlayer.isPaused) remoteController.playOrPause();
		},
		seek: (seconds) => {
			if (!remotePlayer || !remoteController) return;
			remotePlayer.currentTime = seconds;
			remoteController.seek();
		},
		stop: () => stopCast()
	});
}

export function stopCast() {
	const wasCasting = player.casting;
	if (wasCasting) void flushProgress(false);
	setCasting(false);
	player.playing = false;
	castState.connected = false;
	castState.deviceName = null;
	stopFlushTimer();
	if (castContext) {
		try {
			castContext.endCurrentSession(true);
		} catch {
			// ignore endSession errors
		}
	}
}

export async function startCast(episode: Episode): Promise<boolean> {
	if (castState.loading) return false;
	castState.loading = true;
	try {
		if (!castAvailable()) return false;
		const sessionRes = await apiRequest<CastSessionResponse>(
			`/api/v1/cast/sessions?episode_id=${episode.id}`,
			{ method: 'POST' }
		);
		await loadCastSdk();
		const w = window as unknown as { cast: AnyCast };
		const cast = w.cast;
		const chromeCast = getChromeCast();
		if (!chromeCast) {
			console.error('Chromecast SDK loaded without chrome.cast namespace');
			return false;
		}
		setupCastContext(cast, chromeCast);
		if (!castContext) return false;
		attachContextListeners(cast);
		setupRemotePlayer(cast);
		ensureController();
		if (!castContext.getCurrentSession()) {
			await castContext.requestSession();
		}
		const castSession = castContext.getCurrentSession();
		if (!castSession) return false;

		const payload = castMetadataPayload({
			media_url: sessionRes.media_url,
			content_type: sessionRes.content_type,
			title: sessionRes.title,
			subtitle: sessionRes.subtitle,
			artwork_url: sessionRes.artwork_url,
			position_seconds: sessionRes.position_seconds
		});
		const mediaInfo = new chromeCast.media.MediaInfo(payload.contentId, payload.contentType);
		mediaInfo.streamType = chromeCast.media.StreamType.BUFFERED;
		const metadata = new chromeCast.media.GenericMediaMetadata();
		metadata.title = payload.title;
		if (payload.subtitle) metadata.subtitle = payload.subtitle;
		if (payload.images.length > 0) {
			metadata.images = payload.images.map((url) => new chromeCast.media.Image(url, undefined));
		}
		mediaInfo.metadata = metadata;
		const request = new chromeCast.media.LoadRequest(mediaInfo);
		request.autoplay = true;
		request.currentTime = payload.startTime;

		pauseLocalAudio();
		player.current = episode;
		player.position = payload.startTime;
		player.duration = sessionRes.duration_seconds ?? episode.duration_seconds ?? 0;
		player.chapters = [];
		player.skipSegments = [];
		player.playingFromOffline = false;
		setCasting(true);
		await castSession.loadMedia(request);
		player.playing = true;
		castState.connected = true;
		castState.deviceName = castSession.getCastDevice()?.friendlyName ?? null;
		startFlushTimer();
		return true;
	} catch (error) {
		console.error('Failed to start Chromecast session', error);
		if (player.casting) {
			stopCast();
		}
		return false;
	} finally {
		castState.loading = false;
	}
}
