<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Input } from '$lib/components/ui/input';
	import { messages } from '$lib/i18n/index.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import type { NavSection, SectionId } from '../settings-sections';

	let {
		sections,
		onSelect,
		children
	}: {
		sections: NavSection[];
		onSelect: (id: SectionId) => void;
		children: Snippet;
	} = $props();

	const t = $derived(messages());
	let query = $state('');
	const trimmedQuery = $derived(query.trim());
	const results = $derived.by(() => {
		const needle = trimmedQuery.toLowerCase();
		if (!needle) return [];
		return sections.filter((section) =>
			[section.label, ...section.keywords].some((term) => term.toLowerCase().includes(needle))
		);
	});

	function pick(id: SectionId) {
		query = '';
		onSelect(id);
	}
</script>

<div class="relative">
	<SearchIcon
		class="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
	/>
	<Input
		bind:value={query}
		placeholder={t.settings.searchPlaceholder}
		aria-label={t.settings.searchPlaceholder}
		class="ps-9"
	/>
</div>

{#if trimmedQuery}
	{#if results.length === 0}
		<p class="text-sm text-muted-foreground">{t.settings.noSearchResults}</p>
	{:else}
		<div class="flex flex-col divide-y divide-border rounded-xl border border-border">
			{#each results as section (section.id)}
				<button
					type="button"
					class="flex flex-col items-start gap-0.5 px-4 py-3 text-start hover:bg-muted/40"
					onclick={() => pick(section.id)}
				>
					<span class="text-sm font-medium">{section.label}</span>
					<span class="line-clamp-1 text-xs text-muted-foreground">
						{section.keywords.slice(0, 4).join(' · ')}
					</span>
				</button>
			{/each}
		</div>
	{/if}
{:else}
	{@render children()}
{/if}
