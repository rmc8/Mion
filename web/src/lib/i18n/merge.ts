import type { LocaleMessages, Messages } from './messages/en';

function isMessageRecord(value: unknown): value is Record<string, unknown> {
	return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function mergeTree(base: unknown, override: unknown): unknown {
	if (typeof base === 'string') {
		return typeof override === 'string' ? override : base;
	}
	if (!isMessageRecord(base)) return base;
	const overrideRecord = isMessageRecord(override) ? override : {};
	const result: Record<string, unknown> = {};
	for (const [key, value] of Object.entries(base)) {
		result[key] = mergeTree(value, overrideRecord[key]);
	}
	return result;
}

/** Merges translated overrides over the English dictionary so missing keys fall back cleanly. */
export function mergeMessages(base: Messages, override: LocaleMessages): Messages {
	return mergeTree(base, override) as Messages;
}
