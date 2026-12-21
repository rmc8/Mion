<script lang="ts">
	import { onMount } from 'svelte';

	let apiVersion = $state<string | null>(null);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			const res = await fetch('/api/version');
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			const data = await res.json();
			apiVersion = data.laravel ?? 'connected';
		} catch (e) {
			error = e instanceof Error ? e.message : 'failed to reach API';
		}
	});
</script>

<h1>Mion</h1>
<p>Self-hosted podcast server.</p>

{#if apiVersion}
	<p>Backend API: <strong>{apiVersion}</strong></p>
{:else if error}
	<p>Backend API: unavailable ({error})</p>
{:else}
	<p>Checking backend API…</p>
{/if}
