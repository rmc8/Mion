import { describe, expect, it } from 'vitest';
import { personKey } from './persons';

describe('personKey', () => {
	it('normalizes href when present', () => {
		expect(personKey('Alice', 'https://Example.com/Alice/')).toBe('href:https://example.com/alice');
	});

	it('falls back to the lowercase trimmed name', () => {
		expect(personKey('  Alice  ', null)).toBe('name:alice');
		expect(personKey('Bob', '   ')).toBe('name:bob');
	});
});
