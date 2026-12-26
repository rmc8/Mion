let audioEl: HTMLMediaElement | null = null;
let audioCtx: AudioContext | null = null;
let sourceNode: MediaElementAudioSourceNode | null = null;
let analyserNode: AnalyserNode | null = null;
let compressorNode: DynamicsCompressorNode | null = null;
let boostGainNode: GainNode | null = null;

export function attachVoiceBoostAudio(element: HTMLMediaElement | null): void {
	audioEl = element;
}

export function isSameOriginOrBlob(src: string): boolean {
	if (!src || typeof window === 'undefined') return false;
	if (src.startsWith('blob:') || src.startsWith('/')) return true;
	try {
		return new URL(src).origin === window.location.origin;
	} catch {
		return false;
	}
}

export function sampleRms(): number | null {
	if (!analyserNode) return null;
	const data = new Float32Array(analyserNode.fftSize);
	analyserNode.getFloatTimeDomainData(data);
	let sum = 0;
	for (const value of data) sum += value * value;
	return Math.sqrt(sum / data.length);
}

export function applyVoiceBoostGraph(voiceBoost: boolean, _trimSilence = false): boolean {
	if (!audioEl) return false;
	// Calling createMediaElementSource on a cross-origin stream without CORS headers
	// silences or stalls audio in browsers; only route same-origin / offline blob audio.
	if (!audioCtx && !isSameOriginOrBlob(audioEl.currentSrc || audioEl.src)) {
		return false;
	}
	try {
		if (!audioCtx && typeof AudioContext !== 'undefined') {
			audioCtx = new AudioContext();
			sourceNode = audioCtx.createMediaElementSource(audioEl);
			analyserNode = audioCtx.createAnalyser();
			analyserNode.fftSize = 2048;
			compressorNode = audioCtx.createDynamicsCompressor();
			compressorNode.threshold.value = -24;
			compressorNode.knee.value = 18;
			compressorNode.ratio.value = 4;
			compressorNode.attack.value = 0.005;
			compressorNode.release.value = 0.15;
			boostGainNode = audioCtx.createGain();
			boostGainNode.gain.value = 1.0;

			sourceNode.connect(analyserNode);
			analyserNode.connect(compressorNode);
			compressorNode.connect(boostGainNode);
			boostGainNode.connect(audioCtx.destination);
		}
		if (audioCtx?.state === 'suspended') {
			void audioCtx.resume();
		}
		if (compressorNode && boostGainNode) {
			const canBoost = voiceBoost && isSameOriginOrBlob(audioEl.currentSrc || audioEl.src);
			compressorNode.ratio.value = canBoost ? 5 : 1;
			compressorNode.threshold.value = canBoost ? -26 : 0;
			boostGainNode.gain.value = canBoost ? 1.55 : 1.0;
		}
		return true;
	} catch {
		return false;
	}
}

export function toggleVoiceBoostState(current: boolean): boolean | null {
	const next = !current;
	if (next && audioEl && !audioCtx && !isSameOriginOrBlob(audioEl.currentSrc || audioEl.src)) {
		return null;
	}
	applyVoiceBoostGraph(next);
	return next;
}
