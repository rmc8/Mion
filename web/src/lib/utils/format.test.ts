import { describe, expect, it } from 'vitest';
import { formatBytes, formatDate, formatDuration, formatHumanDuration, parseDurationInput } from './format';

describe('formatDuration', () => {
	it('formats durations under one hour as m:ss', () => {
		expect(formatDuration(0)).toBe('0:00');
		expect(formatDuration(5)).toBe('0:05');
		expect(formatDuration(65)).toBe('1:05');
		expect(formatDuration(3599)).toBe('59:59');
	});

	it('formats durations of one hour or more as h:mm:ss', () => {
		expect(formatDuration(3600)).toBe('1:00:00');
		expect(formatDuration(3661)).toBe('1:01:01');
		expect(formatDuration(86399)).toBe('23:59:59');
	});

	it('rounds fractional seconds', () => {
		expect(formatDuration(59.6)).toBe('1:00');
	});

	it('returns 0:00 for negative or non-finite input', () => {
		expect(formatDuration(-1)).toBe('0:00');
		expect(formatDuration(Number.NaN)).toBe('0:00');
		expect(formatDuration(Number.POSITIVE_INFINITY)).toBe('0:00');
	});
});

describe('parseDurationInput', () => {
	it('parses clock style inputs', () => {
		expect(parseDurationInput('0:05')).toBe(5);
		expect(parseDurationInput('12:34')).toBe(754);
		expect(parseDurationInput('1:02:03')).toBe(3723);
	});

	it('parses plain seconds', () => {
		expect(parseDurationInput('90')).toBe(90);
		expect(parseDurationInput('90.9')).toBe(90);
	});

	it('rejects invalid input', () => {
		expect(parseDurationInput('')).toBeNull();
		expect(parseDurationInput('1:60')).toBeNull();
		expect(parseDurationInput('1:2:3:4')).toBeNull();
		expect(parseDurationInput('-5')).toBeNull();
		expect(parseDurationInput('abc')).toBeNull();
		expect(parseDurationInput('1:xx')).toBeNull();
	});
});

describe('formatHumanDuration', () => {
	it('formats days, hours, and minutes', () => {
		expect(formatHumanDuration(90061)).toBe('1d 1h 1m');
		expect(formatHumanDuration(3600)).toBe('1h 0m');
		expect(formatHumanDuration(90)).toBe('1m');
	});

	it('formats short sessions in seconds', () => {
		expect(formatHumanDuration(15)).toBe('15s');
		expect(formatHumanDuration(59)).toBe('59s');
	});

	it('returns 0s for zero, negative, or non-finite input', () => {
		expect(formatHumanDuration(0)).toBe('0s');
		expect(formatHumanDuration(-10)).toBe('0s');
		expect(formatHumanDuration(Number.NaN)).toBe('0s');
	});
});

describe('formatBytes', () => {
	it('uses binary units', () => {
		expect(formatBytes(0)).toBe('0 B');
		expect(formatBytes(1023)).toBe('1023 B');
		expect(formatBytes(1024)).toBe('1.0 KB');
		expect(formatBytes(1024 * 1024)).toBe('1.0 MB');
		expect(formatBytes(1024 * 1024 * 1024)).toBe('1.00 GB');
		expect(formatBytes(1536 * 1024)).toBe('1.5 MB');
	});
});

describe('formatDate', () => {
	it('returns empty string for null or invalid dates', () => {
		expect(formatDate(null, 'en')).toBe('');
		expect(formatDate('not-a-date', 'en')).toBe('');
	});

	it('formats valid ISO dates', () => {
		const value = '2025-01-15T12:00:00Z';
		expect(formatDate(value, 'en')).toMatch(/2025/);
		expect(formatDate(value, 'ja')).toMatch(/2025/);
	});
});
