<script lang="ts">
	import * as Dialog from '$lib/components/ui/dialog';
	import { messages } from '$lib/i18n/index.svelte';
	import { player } from '$lib/stores/player.svelte';

	let { open = $bindable() }: { open: boolean } = $props();

	const t = $derived(messages());
	const shortcuts = $derived([
		{ keys: ['Space', 'K'], label: `${t.common.play} / ${t.common.pause}` },
		{ keys: ['←', 'J'], label: `${t.shortcuts.skipBack} (−${player.skipBackSeconds}s)` },
		{ keys: ['→', 'L'], label: `${t.shortcuts.skipForward} (+${player.skipForwardSeconds}s)` },
		{ keys: ['M'], label: t.player.mute },
		{ keys: ['[', ']'], label: t.player.speed },
		{ keys: ['B'], label: t.bookmarks.add },
		{ keys: ['/'], label: t.nav.search },
		{ keys: ['H'], label: t.nav.hosts },
		{ keys: ['?'], label: t.shortcuts.title },
		{ keys: ['Esc'], label: t.common.cancel }
	]);
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>{t.shortcuts.title}</Dialog.Title>
			<Dialog.Description class="sr-only">{t.shortcuts.title}</Dialog.Description>
		</Dialog.Header>
		<ul class="flex flex-col divide-y divide-border">
			{#each shortcuts as item (item.label)}
				<li class="flex items-center justify-between gap-4 py-2 text-sm">
					<span class="text-muted-foreground">{item.label}</span>
					<span class="flex shrink-0 items-center gap-1">
						{#each item.keys as key, index (key)}
							{#if index > 0}
								<span class="text-muted-foreground/60">/</span>
							{/if}
							<kbd
								class="inline-flex min-w-5 items-center justify-center rounded border border-border/80 bg-secondary/70 px-1.5 py-0.5 font-mono text-[11px] leading-none font-medium text-foreground/85 shadow-[0_1px_0_0_var(--border)]"
							>
								{key}
							</kbd>
						{/each}
					</span>
				</li>
			{/each}
		</ul>
	</Dialog.Content>
</Dialog.Root>
