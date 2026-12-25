<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Card from '$lib/components/ui/card';
	import { Separator } from '$lib/components/ui/separator';
	import { Button } from '$lib/components/ui/button';
	import { apiRequest } from '$lib/api/client.svelte';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { getDiagnosticErrors } from '$lib/diagnostics.svelte';
	import { formatDiagnostics } from '$lib/diagnostics-format';
	import CopyIcon from '@lucide/svelte/icons/copy';

	const t = $derived(messages());
	const errors = $derived(getDiagnosticErrors());
	let serverVersion = $state<string | null>(null);
	let laravelVersion = $state<string | null>(null);

	onMount(() => {
		void apiRequest<{ mion?: string; laravel?: string }>('/api/v1/version')
			.then((res) => {
				serverVersion = res.mion ?? null;
				laravelVersion = res.laravel ?? null;
			})
			.catch(() => {
				serverVersion = null;
			});
	});

	async function copyDiagnostics() {
		const text = formatDiagnostics({
			serverVersion,
			laravelVersion,
			url: typeof window !== 'undefined' ? window.location.href : '',
			locale: i18n.locale,
			userAgent: typeof navigator !== 'undefined' ? navigator.userAgent : '',
			errors
		});
		try {
			await navigator.clipboard.writeText(text);
			toast(t.diagnostics.copied);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}
</script>

<Card.Root>
	<Card.Header>
		<Card.Title class="text-sm font-medium">{t.diagnostics.title}</Card.Title>
		<Card.Description class="text-xs">{t.diagnostics.description}</Card.Description>
		<Card.Action>
			<Button size="sm" variant="outline" onclick={() => void copyDiagnostics()}>
				<CopyIcon data-icon="inline-start" />
				{t.diagnostics.copy}
			</Button>
		</Card.Action>
	</Card.Header>
	<Card.Content class="flex flex-col gap-3 text-xs">
		<dl class="grid grid-cols-1 gap-1 sm:grid-cols-[9rem_minmax(0,1fr)]">
			<dt class="text-muted-foreground">{t.diagnostics.serverVersion}</dt>
			<dd class="break-all font-mono">{serverVersion ?? '—'}</dd>
			<dt class="text-muted-foreground">{t.diagnostics.client}</dt>
			<dd class="break-all font-mono">{typeof navigator !== 'undefined' ? navigator.userAgent : '—'}</dd>
		</dl>
		<Separator />
		<div class="flex flex-col gap-1">
			<span class="text-muted-foreground">{t.diagnostics.recentErrors}</span>
			{#if errors.length === 0}
				<p class="text-muted-foreground">{t.diagnostics.noErrors}</p>
			{:else}
				<ul class="flex flex-col gap-1">
					{#each errors as entry, index (index)}
						<li class="break-all font-mono text-[11px] text-muted-foreground">
							{entry.at} · {entry.source}{entry.code ? ` [${entry.code}]` : ''} · {entry.message}
						</li>
					{/each}
				</ul>
			{/if}
		</div>
	</Card.Content>
</Card.Root>
