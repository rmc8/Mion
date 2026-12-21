<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Badge } from '$lib/components/ui/badge';

	let apiVersion = $state<string | null>(null);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			const res = await fetch('/api/v1/version');
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			const data = await res.json();
			apiVersion = data.laravel ?? 'connected';
		} catch (e) {
			error = e instanceof Error ? e.message : 'failed to reach API';
		}
	});
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">Mion</h1>
		<p class="text-sm text-muted-foreground">Self-hosted podcast server</p>
	</div>

	<Card.Root class="max-w-md">
		<Card.Header>
			<Card.Title>Backend status</Card.Title>
			<Card.Description>Laravel for Rust API connection</Card.Description>
		</Card.Header>
		<Card.Content>
			{#if apiVersion}
				<div class="flex items-center gap-2">
					<Badge>Connected</Badge>
					<span class="font-mono text-sm text-muted-foreground tabular-nums">{apiVersion}</span>
				</div>
			{:else if error}
				<div class="flex items-center gap-2">
					<Badge variant="destructive">Unavailable</Badge>
					<span class="text-sm text-muted-foreground">{error}</span>
				</div>
			{:else}
				<p class="text-sm text-muted-foreground">Checking backend API…</p>
			{/if}
		</Card.Content>
	</Card.Root>
</div>
