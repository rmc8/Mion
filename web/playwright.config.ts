import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: './e2e',
	timeout: 45_000,
	expect: { timeout: 10_000 },
	fullyParallel: false,
	workers: 1,
	reporter: process.env.CI ? 'line' : 'list',
	use: {
		baseURL: 'http://127.0.0.1:8123',
		channel: process.env.PLAYWRIGHT_CHANNEL || undefined,
		trace: 'retain-on-failure'
	},
	webServer: {
		command: 'node e2e/start-backend.mjs',
		url: 'http://127.0.0.1:8123/up',
		reuseExistingServer: !process.env.CI,
		timeout: 120_000
	}
});
