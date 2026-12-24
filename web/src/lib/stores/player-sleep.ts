import { sleepRemainingSeconds } from './player-logic';

export type SleepTimerMode = 'off' | 'duration' | 'end_of_episode';

export interface SleepTimerTarget {
	sleepMode: SleepTimerMode;
	sleepRemainingSeconds: number;
}

export interface SleepTimer {
	setMinutes(minutes: number): void;
	setEndOfEpisode(): void;
	clear(): void;
}

export function createSleepTimer(target: SleepTimerTarget, onExpire: () => void): SleepTimer {
	let sleepEndsAtMs: number | null = null;
	let sleepInterval: ReturnType<typeof setInterval> | null = null;

	function stopInterval() {
		if (sleepInterval !== null) {
			clearInterval(sleepInterval);
			sleepInterval = null;
		}
	}

	function clear() {
		stopInterval();
		sleepEndsAtMs = null;
		target.sleepMode = 'off';
		target.sleepRemainingSeconds = 0;
	}

	function setMinutes(minutes: number) {
		stopInterval();
		if (minutes <= 0) {
			clear();
			return;
		}
		sleepEndsAtMs = Date.now() + minutes * 60_000;
		target.sleepMode = 'duration';
		target.sleepRemainingSeconds = minutes * 60;
		sleepInterval = setInterval(() => {
			if (sleepEndsAtMs === null) {
				stopInterval();
				return;
			}
			const remaining = sleepRemainingSeconds(sleepEndsAtMs, Date.now());
			target.sleepRemainingSeconds = remaining;
			if (remaining <= 0) {
				clear();
				onExpire();
			}
		}, 1000);
	}

	function setEndOfEpisode() {
		stopInterval();
		sleepEndsAtMs = null;
		target.sleepMode = 'end_of_episode';
		target.sleepRemainingSeconds = 0;
	}

	return { setMinutes, setEndOfEpisode, clear };
}
