<script lang="ts">
	import type { Snippet } from 'svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import * as Card from '$lib/components/ui/card';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';

	let { children }: { children: Snippet } = $props();
	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
<details class="group">
	<summary
		class="flex cursor-pointer list-none items-center justify-between gap-2 rounded-t-xl px-4 py-4 text-sm font-medium focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50 [&::-webkit-details-marker]:hidden"
	>
		<span>{t.settings.advanced}</span>
		<ChevronDownIcon
			class="size-4 shrink-0 text-muted-foreground transition-transform duration-200 group-open:rotate-180"
		/>
	</summary>
	<div class="flex flex-col gap-4 px-4 pb-4">
		{@render children()}
	</div>
</details>
</Card.Root>
