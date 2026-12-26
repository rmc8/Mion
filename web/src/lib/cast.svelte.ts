import { apiRequest, type CastSessionResponse, type Episode } from '$lib/api/client.svelte';
import {
	flushProgress,
	pauseLocalAudio,
	player,
	registerCastController,
	setCasting
} from '$lib/stores/player.svelte';
import { castMetadataPayload, isCastBrowserSupported } from './cast-logic';

interface CastMediaMetadata {
	title?: string;
	subtitle?: string;
	images?: unknown[];
}

interface CastMediaInfo {
	streamType: string;
	metadata?: CastMediaMetadata;
}

interface CastLoadRequest {
	autoplay: boolean;
	currentTime: number;
}

interface CastDevice {
	friendlyName?: string;
}

interface CastSession {
	getCastDevice(): CastDevice | null;
	loadMedia(request: CastLoadRequest): Promise<void>;
}

interface CastContext {
	setOptions(options: { receiverApplicationId: string; autoJoinPolicy: string }): void;
	addEventListener(event: string, handler: () => void): void;
	getCurrentSession(): CastSession | null;
	requestSession(): Promise<void>;
	endCurrentSession(stopCasting: boolean): void;
}

interface RemotePlayer {
	isMediaLoaded: boolean;
	isPaused: boolean;
	currentTime: number;
	duration: number;
}

interface RemotePlayerController {
	playOrPause(): void;
	seek(): void;
	addEventListener(event: string | undefined, handler: () => void): void;
}

interface CastFramework {
	CastContext: { getInstance(): CastContext };
	CastContextEventType: { CAST_STATE_CHANGED: string; SESSION_STATE_CHANGED: string };
	RemotePlayer: new () => RemotePlayer;
	RemotePlayerController: new (player: RemotePlayer) => RemotePlayerController;
	RemotePlayerEventType: {
		CURRENT_TIME_CHANGED?: string;
		IS_PAUSED_CHANGED?: string;
		DURATION_CHANGED?: string;
		IS_MEDIA_LOADED_CHANGED?: string;
	};
}

interface CastNamespace {
	framework: CastFramework;
}

interface ChromeCastMedia {
	DEFAULT_MEDIA_RECEIVER_APP_ID: string;
	MediaInfo: new (contentId: string, contentType: string) => CastMediaInfo;
	StreamType: { BUFFERED: string };
	GenericMediaMetadata: new () => CastMediaMetadata;
	Image: new (url: string, width?: number | undefined) => unknown;
	LoadRequest: new (mediaInfo: CastMediaInfo) => CastLoadRequest;
}

interface ChromeCastNamespace {
	media: ChromeCastMedia;
	AutoJoinPolicy: { ORIGIN_SCOPED: string };
}

declare global {
	interface Window {
		cast?: CastNamespace;
		__onGCastApiAvailable?: (available: boolean) => void;
		chrome?: { cast?: ChromeCastNamespace };
	}
}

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
let castContext: CastContext | null = null;
let remotePlayer: RemotePlayer | null = null;
let remoteController: RemotePlayerController | null = null;
let controllerRegistered = false;
let contextListenersAttached = false;
let flushTimer: ReturnType<typeof setInterval> | null = null;

export function castAvailable(): boolean {
	return typeof navigator !== 'undefined' && isCastBrowserSupported(navigator.userAgent);
}

function loadCastSdk(): Promise<void> {
	if (sdkPromise) return sdkPromise;
	if (window.cast?.framework) {
		sdkPromise = Promise.resolve();
		return sdkPromise;
	}
	const { promise, resolve, reject } = Promise.withResolvers<void>();
	const timeout = setTimeout(() => reject(new Error('timeout')), 8000);
	window.__onGCastApiAvailable = (available: boolean) => {
		clearTimeout(timeout);
		if (available && window.cast?.framework) resolve();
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
	sdkPromise = promise.catch((error: unknown) => {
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

function getChromeCast(): ChromeCastNamespace | null {
	return window.chrome?.cast ?? null;
}

function setupCastContext(cast: CastNamespace, chromeCast: ChromeCastNamespace) {
	if (castContext) return;
	castContext = cast.framework.CastContext.getInstance();
	castContext?.setOptions({
		receiverApplicationId: chromeCast.media.DEFAULT_MEDIA_RECEIVER_APP_ID,
		autoJoinPolicy: chromeCast.AutoJoinPolicy.ORIGIN_SCOPED
	});
}

function attachContextListeners(cast: CastNamespace) {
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

function setupRemotePlayer(cast: CastNamespace) {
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

export function stopCast(): void {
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
		const chromeCast = getChromeCast();
		const cast = window.cast;
		if (!chromeCast || !cast) {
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
			metadata.images = payload.images.map((url) => new chromeCast.media.Image(url));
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
