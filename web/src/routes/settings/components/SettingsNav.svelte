<script lang="ts">
	import * as Select from '$lib/components/ui/select';
	import { messages } from '$lib/i18n/index.svelte';
	import { cn } from '$lib/utils';
	import type { NavSection, SectionId } from '../settings-sections';

	let {
		sections,
		activeSection,
		onSelect
	}: {
		sections: NavSection[];
		activeSection: SectionId;
		onSelect: (id: SectionId) => void;
	} = $props();

	const t = $derived(messages());
	const currentSectionLabel = $derived(
		sections.find((section) => section.id === activeSection)?.label ?? ''
	);
</script>

<div class="md:hidden">
	<Select.Root
		type="single"
		value={activeSection}
		onValueChange={(value) => {
			const section = sections.find((item) => item.id === value);
			if (section) onSelect(section.id);
		}}
	>
		<Select.Trigger class="w-full" aria-label={t.settings.title}>{currentSectionLabel}</Select.Trigger>
		<Select.Content>
			<Select.Group>
				{#each sections as section (section.id)}
					<Select.Item value={section.id} label={section.label} />
				{/each}
			</Select.Group>
		</Select.Content>
	</Select.Root>
</div>

<nav
	aria-label={t.settings.title}
	class="hidden md:sticky md:top-20 md:flex md:flex-col md:gap-1 md:self-start"
>
	{#each sections as section (section.id)}
		<button
			type="button"
			onclick={() => onSelect(section.id)}
			aria-current={activeSection === section.id ? 'page' : undefined}
			class={cn(
				'flex h-9 items-center gap-2 rounded-md px-3 text-start text-sm transition-colors',
				activeSection === section.id
					? 'bg-secondary text-foreground'
					: 'text-muted-foreground hover:bg-muted/50 hover:text-foreground'
			)}
		>
			<span class="flex h-3 w-3 shrink-0 items-end justify-center gap-[2px]" aria-hidden="true">
				{#if activeSection === section.id}
					<span class="h-1.5 w-0.5 rounded-full bg-primary"></span>
					<span class="h-3 w-0.5 rounded-full bg-primary"></span>
					<span class="h-2 w-0.5 rounded-full bg-primary"></span>
				{/if}
			</span>
			<span class="truncate">{section.label}</span>
		</button>
	{/each}
</nav>
