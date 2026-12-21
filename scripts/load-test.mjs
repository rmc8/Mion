#!/usr/bin/env node
// Minimal dependency-free load tester for a running Mion instance.
//
// Usage:
//   node scripts/load-test.mjs --url http://127.0.0.1:8000 --api-key <key> \
//     --path /api/v1/podcasts --requests 200 --concurrency 10
//   node scripts/load-test.mjs --url http://127.0.0.1:8000 --path /up --requests 500

function parseArgs(argv) {
	const args = {
		url: 'http://127.0.0.1:8000',
		path: '/up',
		method: 'GET',
		'api-key': '',
		requests: '100',
		concurrency: '5',
		'timeout-ms': '10000'
	};
	for (let i = 0; i < argv.length; i += 1) {
		const item = argv[i];
		if (!item.startsWith('--')) continue;
		const key = item.slice(2);
		const value = argv[i + 1];
		if (value === undefined || value.startsWith('--')) {
			args[key] = 'true';
		} else {
			args[key] = value;
			i += 1;
		}
	}
	return args;
}

const args = parseArgs(process.argv.slice(2));
const baseUrl = args.url.replace(/\/+$/, '');
const path = args.path.startsWith('/') ? args.path : `/${args.path}`;
const url = `${baseUrl}${path}`;
const method = args.method.toUpperCase();
const total = Math.max(1, Number.parseInt(args.requests, 10) || 100);
const concurrency = Math.max(1, Math.min(total, Number.parseInt(args.concurrency, 10) || 5));
const timeoutMs = Math.max(100, Number.parseInt(args['timeout-ms'], 10) || 10000);

const headers = {};
if (args['api-key']) {
	headers['X-API-Key'] = args['api-key'];
}

const latencies = [];
let errors = 0;
let completed = 0;
let nextIndex = 0;

async function worker() {
	while (true) {
		const index = nextIndex;
		nextIndex += 1;
		if (index >= total) return;
		const started = performance.now();
		try {
			const response = await fetch(url, {
				method,
				headers,
				signal: AbortSignal.timeout(timeoutMs)
			});
			await response.arrayBuffer();
			if (!response.ok) errors += 1;
		} catch {
			errors += 1;
		}
		latencies.push(performance.now() - started);
		completed += 1;
		if (completed % Math.max(1, Math.floor(total / 10)) === 0) {
			process.stderr.write(`progress ${completed}/${total}\n`);
		}
	}
}

function percentile(sorted, p) {
	if (sorted.length === 0) return 0;
	const index = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
	return sorted[Math.max(0, index)];
}

const startedAt = performance.now();
await Promise.all(Array.from({ length: concurrency }, () => worker()));
const elapsedMs = performance.now() - startedAt;
const sorted = [...latencies].sort((a, b) => a - b);
const rps = total / (elapsedMs / 1000);

console.log(
	JSON.stringify(
		{
			url,
			method,
			requests: total,
			concurrency,
			errors,
			elapsed_ms: Number(elapsedMs.toFixed(1)),
			rps: Number(rps.toFixed(1)),
			latency_ms: {
				min: Number((sorted[0] ?? 0).toFixed(2)),
				p50: Number(percentile(sorted, 50).toFixed(2)),
				p95: Number(percentile(sorted, 95).toFixed(2)),
				p99: Number(percentile(sorted, 99).toFixed(2)),
				max: Number((sorted[sorted.length - 1] ?? 0).toFixed(2))
			}
		},
		null,
		2
	)
);

if (errors === total) process.exitCode = 1;
