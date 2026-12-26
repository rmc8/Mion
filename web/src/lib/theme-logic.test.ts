import { describe, expect, it } from 'vitest';
import {
	addThemePreset,
	createThemePreset,
	DEFAULT_CUSTOM_ACCENT,
	normalizeHex,
	parseDensity,
	parseFont,
	parseRadius,
	parseScale,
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
	density: 'compact',
	font: 'serif',
	radius: 'rounded',
	scale: 'large'
};

describe('theme-logic', () => {
	it('normalizes hex colors and density values', () => {
		expect(normalizeHex(' #AABBCC ')).toBe('#aabbcc');
		expect(normalizeHex('#abc')).toBeNull();
		expect(parseDensity('compact')).toBe('compact');
		expect(parseDensity('weird')).toBe('comfortable');
		expect(parseDensity(null)).toBe('comfortable');
		expect(parseFont('mono')).toBe('mono');
		expect(parseFont('comic')).toBe('sans');
		expect(parseRadius('square')).toBe('square');
		expect(parseRadius(null)).toBe('default');
		expect(parseScale('small')).toBe('small');
		expect(parseScale('huge')).toBe('default');
	});

	it('parses and serializes presets, dropping malformed entries', () => {
		const raw = JSON.stringify([
			base,
			{ id: 'bad', name: 'Bad', mode: 'neon', accent: 'blue' },
			{ ...base, id: 'p2', name: 'Light', customColor: 'nope' },
			{ id: 'legacy', name: 'Legacy', mode: 'light', accent: 'green', density: 'comfortable' }
		]);
		const presets = parseThemePresets(raw);
		expect(presets).toHaveLength(3);
		const [first, second, third] = presets;
		expect(first).toEqual(base);
		expect(second).toMatchObject({
			customColor: DEFAULT_CUSTOM_ACCENT,
			font: 'serif',
			radius: 'rounded',
			scale: 'large'
		});
		expect(third).toMatchObject({ font: 'sans', radius: 'default', scale: 'default' });
		expect(parseThemePresets('not json')).toEqual([]);
		expect(JSON.parse(serializeThemePresets(presets))).toHaveLength(3);
	});

	it('keeps presets for every palette accent', () => {
		for (const accent of ['neutral', 'rose', 'orange', 'yellow', 'lime', 'green', 'teal', 'blue', 'indigo', 'purple', 'custom'] as const) {
			const presets = parseThemePresets(JSON.stringify([{ ...base, id: `p-${accent}`, accent }]));
			expect(presets.map((preset) => preset.accent)).toEqual([accent]);
		}
	});

	it('adds presets with unique names and removes by id', () => {
		const added = addThemePreset([base], { ...base, id: 'p2', name: 'Night' });
		expect(added.map((item) => item.id)).toEqual(['p2']);
		const second = addThemePreset(added, { ...base, id: 'p3', name: 'Day', mode: 'light' });
		expect(second.map((item) => item.id)).toEqual(['p3', 'p2']);
		expect(removeThemePreset(second, 'p2').map((item) => item.id)).toEqual(['p3']);
	});

	it('builds a preset from state and ignores blank names', () => {
		const preset = createThemePreset('  Dawn  ', {
			mode: 'light',
			accent: 'custom',
			customColor: '#FF0000',
			density: 'compact',
			font: 'serif',
			radius: 'rounded',
			scale: 'large'
		}, 'id1');
		expect(preset.name).toBe('Dawn');
		expect(preset.customColor).toBe('#ff0000');
		expect(preset.font).toBe('serif');
		expect(preset.radius).toBe('rounded');
		expect(preset.scale).toBe('large');
		expect(addThemePreset([], { ...preset, name: '   ' })).toEqual([]);
	});
});
