<script lang="ts">
	import * as Card from '$lib/components/ui/card';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';

	interface ProjectLink {
		label: string;
		href: string;
	}

	let {
		title,
		links
	}: {
		title: string;
		links: ProjectLink[];
	} = $props();
</script>

<section class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{title}</h2>
	<Card.Root class="gap-0 divide-y divide-border py-0">
		{#each links as link (link.href)}
			<a
				href={link.href}
				target="_blank"
				rel="noopener noreferrer"
				class="flex items-center justify-between gap-4 px-4 py-3 text-sm transition-colors hover:bg-muted/40"
			>
				<span class="font-medium">{link.label}</span>
				<span class="flex min-w-0 items-center gap-1.5 font-mono text-xs text-muted-foreground">
					<span class="truncate">{link.href}</span>
					<ExternalLinkIcon class="size-3.5 shrink-0" />
				</span>
			</a>
		{/each}
	</Card.Root>
</section>
