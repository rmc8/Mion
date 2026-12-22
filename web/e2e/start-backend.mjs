import { spawn, spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '..', '..');
const backendDir = join(root, 'backend');
const bin = process.env.MION_BACKEND_BIN ?? join(backendDir, 'target', 'debug', 'backend');

if (!existsSync(bin)) {
	const built = spawnSync('cargo', ['build', '--manifest-path', join(backendDir, 'Cargo.toml')], {
		stdio: 'inherit'
	});
	if (built.status !== 0) process.exit(built.status ?? 1);
}

const tempDir = mkdtempSync(join(tmpdir(), 'mion-e2e-'));
const env = {
	...process.env,
	APP_ENV: 'local',
	APP_URL: 'http://127.0.0.1:8123',
	APP_KEY: `base64:${randomBytes(32).toString('base64')}`,
	DATA_DIR: join(tempDir, 'data'),
	MEDIA_DIR: join(tempDir, 'media'),
	DATABASE_URL: `sqlite://${join(tempDir, 'mion.sqlite')}?mode=rwc&journal_mode=wal&synchronous=normal&busy_timeout=5000`,
	STATIC_DIR: join(root, 'web', 'build'),
	ALLOW_PRIVATE_URLS: 'true',
	HOST: '127.0.0.1',
	PORT: '8123'
};

const migrated = spawnSync(bin, ['migrate', '--force'], {
	cwd: backendDir,
	env,
	stdio: 'inherit'
});
if (migrated.status !== 0) process.exit(migrated.status ?? 1);

const child = spawn(bin, ['serve', '--host', '127.0.0.1', '--port', '8123'], {
	cwd: backendDir,
	env,
	stdio: 'inherit'
});

const stop = () => {
	if (!child.killed) child.kill('SIGTERM');
};
process.on('SIGTERM', stop);
process.on('SIGINT', stop);
child.on('exit', (code) => process.exit(code ?? 0));
