import tailwindcss from '@tailwindcss/vite';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, loadEnv } from 'vite';

export default defineConfig(({ mode }) => {
	const rawBase = loadEnv(mode, '.', '').BASE_PATH?.trim() ?? '';
	const base = rawBase ? `/${rawBase.replace(/^\/+|\/+$/g, '')}` : '';
	const rewrite = (path: string) => (base ? path.slice(base.length) || '/' : path);

	return {
		plugins: [tailwindcss(), sveltekit()],
		server: {
			proxy: {
				[`${base}/api`]: {
					target: 'http://localhost:8000',
					rewrite
				},
				[`${base}/media`]: {
					target: 'http://localhost:8000',
					rewrite
				}
			}
		}
	};
});
