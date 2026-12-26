<script lang="ts">
	import { page } from '$app/state';
	import { messages } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import { buildMobileTabs, isNavActive } from '$lib/navigation';
	import { cn } from '$lib/utils';

	const t = $derived(messages());
	const tabs = $derived(buildMobileTabs(t));

	function active(href: string): boolean {
		return isNavActive(page.url.pathname, withBase(href));
	}
</script>

<nav
	class="mobile-bottom-nav fixed inset-x-0 bottom-0 z-30 grid h-14 grid-cols-5 border-t border-border bg-background/95 backdrop-blur sm:hidden"
	aria-label={t.nav.menu}
>
	{#each tabs as tab (tab.href)}
		<a
			href={withBase(tab.href)}
			class={cn(
				'flex min-h-11 flex-col items-center justify-center gap-0.5 text-[11px] transition-colors',
				active(tab.href) ? 'font-medium text-foreground' : 'text-muted-foreground'
			)}
			aria-current={active(tab.href) ? 'page' : undefined}
		>
			<tab.icon class="size-5" />
			<span>{tab.label}</span>
		</a>
	{/each}
</nav>
