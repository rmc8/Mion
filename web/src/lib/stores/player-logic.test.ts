import { describe, expect, it } from 'vitest';
import {
	calculateSpeedSaved,
	DEFAULT_PLAYER_PREFS,
	evaluateTrimSilence,
	listenedIncrement,
	normalizeSpeed,
	normalizeVolume,
	parsePlayerPrefs,
	resolvePlaybackSpeed,
	resumePosition,
	sleepRemainingSeconds,
	stepSpeedValue
} from './player-logic';

describe('player logic', () => {
	it('clamps and rounds playback speed', () => {
		expect(normalizeSpeed(0.4)).toBe(0.5);
		expect(normalizeSpeed(4)).toBe(3);
		expect(normalizeSpeed(1.256)).toBe(1.26);
	});

	it('steps through playback speeds and stops at the ends', () => {
		expect(stepSpeedValue(1, 1)).toBe(1.2);
		expect(stepSpeedValue(1, -1)).toBe(0.75);
		expect(stepSpeedValue(3, 1)).toBe(3);
		expect(stepSpeedValue(0.75, -1)).toBe(0.75);
	});

	it('uses podcast speed overrides while deferring the 1.0 default to the app speed', () => {
		expect(resolvePlaybackSpeed(1.5, 1)).toBe(1.5);
		expect(resolvePlaybackSpeed(1, 1.25)).toBe(1.25);
		expect(resolvePlaybackSpeed(null, 1.25)).toBe(1.25);
		expect(resolvePlaybackSpeed(4, 1.25)).toBe(3);
	});

	it('clamps volume between mute and full', () => {
		expect(normalizeVolume(-0.2)).toBe(0);
		expect(normalizeVolume(1.5)).toBe(1);
		expect(normalizeVolume(0.4)).toBe(0.4);
	});

	it('returns defaults for missing or invalid stored preferences', () => {
		expect(parsePlayerPrefs(null)).toEqual(DEFAULT_PLAYER_PREFS);
		expect(parsePlayerPrefs('not json')).toEqual(DEFAULT_PLAYER_PREFS);
		expect(parsePlayerPrefs('[]')).toEqual(DEFAULT_PLAYER_PREFS);
	});

	it('sanitizes stored preference ranges and fills missing fields', () => {
		const prefs = parsePlayerPrefs(
			JSON.stringify({
				speed: 9,
				volume: -1,
				muted: true,
				autoPlay: false,
				showRemaining: true,
				skipBackSeconds: 1,
				skipForwardSeconds: 400,
				autoCompleteRemainingSeconds: 999,
				defaultSkipIntroSeconds: -5
			})
		);
		expect(prefs.speed).toBe(3);
		expect(prefs.volume).toBe(0);
		expect(prefs.muted).toBe(true);
		expect(prefs.autoPlay).toBe(false);
		expect(prefs.showRemaining).toBe(true);
		expect(prefs.skipBackSeconds).toBe(5);
		expect(prefs.skipForwardSeconds).toBe(120);
		expect(prefs.autoCompleteRemainingSeconds).toBe(300);
		expect(prefs.defaultSkipIntroSeconds).toBe(0);
		expect(prefs.defaultSkipOutroSeconds).toBe(DEFAULT_PLAYER_PREFS.defaultSkipOutroSeconds);
	});

	it('counts listened time only for plausible tick deltas', () => {
		expect(listenedIncrement(2, 1.5)).toBe(3);
		expect(listenedIncrement(5, 1.5)).toBe(0);
		expect(listenedIncrement(-1, 1.5)).toBe(0);
	});

	it('calculates time saved by faster playback', () => {
		expect(calculateSpeedSaved(60, 2)).toBe(30);
		expect(calculateSpeedSaved(60, 1)).toBe(0);
		expect(calculateSpeedSaved(60, 0.75)).toBe(0);
	});

	it('computes remaining sleep timer seconds', () => {
		expect(sleepRemainingSeconds(10_500, 10_000)).toBe(1);
		expect(sleepRemainingSeconds(10_000, 10_500)).toBe(0);
	});

	it('resumes from completed, explicit, or saved positions', () => {
		expect(resumePosition({ completed: true, position_seconds: 120 })).toBe(0);
		expect(resumePosition({ completed: false, position_seconds: 120 })).toBe(120);
		expect(resumePosition({ completed: false, position_seconds: 120 }, 45)).toBe(45);
		expect(resumePosition({ completed: false, position_seconds: -10 })).toBe(0);
	});

	it('boosts playback after sustained silence and restores on sound', () => {
		const silent = evaluateTrimSilence(0.001, 450, false, 1);
		expect(silent).toEqual({ silentMs: 500, boosting: true, playbackRate: 4 });
		expect(evaluateTrimSilence(0.001, 450, false, 3.5)).toMatchObject({
			boosting: true,
			playbackRate: 4
		});
		expect(evaluateTrimSilence(0.5, 500, true, 1.5)).toEqual({
			silentMs: 0,
			boosting: false,
			playbackRate: 1.5
		});
		expect(evaluateTrimSilence(0.5, 100, false, 1.5)).toEqual({
			silentMs: 0,
			boosting: false,
			playbackRate: null
		});
		expect(evaluateTrimSilence(null, 500, true, 2)).toEqual({
			silentMs: 0,
			boosting: false,
			playbackRate: 2
		});
	});
});
