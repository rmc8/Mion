import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const apiSource = readFileSync(resolve(root, 'backend/src/routes/api.rs'), 'utf8');
const openapi = JSON.parse(readFileSync(resolve(root, 'backend/openapi.json'), 'utf8'));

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
