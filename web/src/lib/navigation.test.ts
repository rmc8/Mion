import { describe, expect, it } from 'vitest';
import { isNavActive } from './navigation-logic';

describe('navigation helpers', () => {
	it('matches exact routes and nested paths without prefix collisions', () => {
		expect(isNavActive('/podcasts', '/podcasts')).toBe(true);
		expect(isNavActive('/podcasts/42', '/podcasts')).toBe(true);
		expect(isNavActive('/podcasts2', '/podcasts')).toBe(false);
		expect(isNavActive('/base/podcasts/42', '/base/podcasts')).toBe(true);
	});

	it('matches root routes strictly', () => {
		expect(isNavActive('/', '/')).toBe(true);
		expect(isNavActive('/podcasts', '/')).toBe(false);
	});
});
