<script lang="ts">
	import type { Snippet } from 'svelte';
	import { messages } from '$lib/i18n/index.svelte';

	let { children }: { children: Snippet } = $props();
	const t = $derived(messages());
</script>

<details class="rounded-xl border border-border bg-card">
	<summary class="cursor-pointer px-4 py-3 text-sm font-medium">{t.settings.advanced}</summary>
	<div class="flex flex-col gap-4 px-4 pb-4">
		{@render children()}
	</div>
</details>
