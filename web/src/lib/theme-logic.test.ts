import { describe, expect, it } from 'vitest';
import {
	addThemePreset,
	createThemePreset,
	DEFAULT_CUSTOM_ACCENT,
	normalizeHex,
	parseDensity,
	parseThemePresets,
	removeThemePreset,
	serializeThemePresets,
	type ThemePreset
} from './theme-logic';

const base: ThemePreset = {
	id: 'p1',
	name: 'Night',
	mode: 'dark',
	accent: 'blue',
	customColor: '#123456',
	density: 'compact'
};

describe('theme-logic', () => {
	it('normalizes hex colors and density values', () => {
		expect(normalizeHex(' #AABBCC ')).toBe('#aabbcc');
		expect(normalizeHex('#abc')).toBeNull();
		expect(parseDensity('compact')).toBe('compact');
		expect(parseDensity('weird')).toBe('comfortable');
		expect(parseDensity(null)).toBe('comfortable');
	});

	it('parses and serializes presets, dropping malformed entries', () => {
		const raw = JSON.stringify([
			base,
			{ id: 'bad', name: 'Bad', mode: 'neon', accent: 'blue' },
			{ ...base, id: 'p2', name: 'Light', customColor: 'nope' }
		]);
		const presets = parseThemePresets(raw);
		expect(presets).toHaveLength(2);
		expect(presets[0]).toEqual(base);
		expect(presets[1].customColor).toBe(DEFAULT_CUSTOM_ACCENT);
		expect(parseThemePresets('not json')).toEqual([]);
		expect(JSON.parse(serializeThemePresets(presets))).toHaveLength(2);
	});

	it('adds presets with unique names and removes by id', () => {
		const added = addThemePreset([base], { ...base, id: 'p2', name: 'Night' });
		expect(added).toHaveLength(1);
		expect(added[0].id).toBe('p2');
		const second = addThemePreset(added, { ...base, id: 'p3', name: 'Day', mode: 'light' });
		expect(second.map((item) => item.id)).toEqual(['p3', 'p2']);
		expect(removeThemePreset(second, 'p2').map((item) => item.id)).toEqual(['p3']);
	});

	it('builds a preset from state and ignores blank names', () => {
		const preset = createThemePreset('  Dawn  ', {
			mode: 'light',
			accent: 'custom',
			customColor: '#FF0000',
			density: 'compact'
		}, 'id1');
		expect(preset.name).toBe('Dawn');
		expect(preset.customColor).toBe('#ff0000');
		expect(addThemePreset([], { ...preset, name: '   ' })).toEqual([]);
	});
});
