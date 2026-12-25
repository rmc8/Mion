import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const apiSource = readFileSync(resolve(root, 'backend/src/routes/api.rs'), 'utf8');
const openapiPath = resolve(root, 'backend/openapi.json');
const openapi = JSON.parse(readFileSync(openapiPath, 'utf8'));

const routePattern = /\.(get|post|put|patch|delete)\(\s*"([^"]+)"/g;
const missing = [];
let routeCount = 0;
for (const match of apiSource.matchAll(routePattern)) {
	const method = match[1];
	const path = match[2];
	routeCount += 1;
	const item = openapi.paths?.[path];
	if (!item) {
		missing.push(`${method.toUpperCase()} ${path}`);
		continue;
	}
	if (!Object.prototype.hasOwnProperty.call(item, method)) {
		missing.push(`${method.toUpperCase()} ${path} (method missing)`);
	}
}

if (missing.length > 0) {
	console.error(`OpenAPI is missing ${missing.length} route(s) declared in backend/src/routes/api.rs:`);
	for (const entry of missing) console.error(`  - ${entry}`);
	process.exit(1);
}

console.log(`OpenAPI covers all ${routeCount} routes in backend/src/routes/api.rs`);

const schemaPath = resolve(root, 'web/src/lib/api/schema.d.ts');
const tempDir = mkdtempSync(resolve(tmpdir(), 'mion-openapi-'));
const generatedPath = resolve(tempDir, 'schema.d.ts');
try {
	execFileSync(resolve(root, 'web/node_modules/.bin/openapi-typescript'), [openapiPath, '-o', generatedPath], {
		stdio: 'pipe'
	});
	const expected = readFileSync(generatedPath, 'utf8');
	const actual = readFileSync(schemaPath, 'utf8');
	if (expected !== actual) {
		console.error('web/src/lib/api/schema.d.ts is stale; run `pnpm openapi:gen` in web/.');
		process.exit(1);
	}
	console.log('web/src/lib/api/schema.d.ts matches backend/openapi.json');
} finally {
	rmSync(tempDir, { recursive: true, force: true });
}
