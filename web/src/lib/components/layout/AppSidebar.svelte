<script lang="ts">
	import { page } from '$app/state';
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import { buildNavItems, isNavActive } from '$lib/navigation';
	import PanelLeftCloseIcon from '@lucide/svelte/icons/panel-left-close';
	import PanelLeftOpenIcon from '@lucide/svelte/icons/panel-left-open';

	let {
		collapsed,
		compactHeader,
		onToggle
	}: {
		collapsed: boolean;
		compactHeader: boolean;
		onToggle: () => void;
	} = $props();

	const t = $derived(messages());
	const navItems = $derived(buildNavItems(t));
	const toggleLabel = $derived(collapsed ? t.nav.expandSidebar : t.nav.collapseSidebar);

	function active(href: string): boolean {
		return isNavActive(page.url.pathname, withBase(href));
	}
</script>

<aside
	class="fixed inset-y-0 start-0 z-30 hidden flex-col border-e border-border bg-background transition-[width] duration-200 lg:flex {collapsed
		? 'w-14'
		: 'w-56'}"
	aria-label={t.nav.menu}
>
	<div
		class="flex shrink-0 items-center justify-end border-b border-border px-2 transition-[height] duration-200 {compactHeader
			? 'h-11'
			: 'h-14'}"
	>
		<Button
			variant="ghost"
			size="icon-sm"
			onclick={onToggle}
			aria-label={toggleLabel}
			title={toggleLabel}
			aria-expanded={!collapsed}
		>
			{#if collapsed}
				<PanelLeftOpenIcon />
			{:else}
				<PanelLeftCloseIcon />
			{/if}
		</Button>
	</div>
	<nav class="flex flex-1 flex-col gap-1 overflow-y-auto px-2 py-3">
		{#each navItems as item (item.href)}
			<a
				href={withBase(item.href)}
				title={collapsed ? item.label : undefined}
				aria-current={active(item.href) ? 'page' : undefined}
				class="flex min-h-10 items-center gap-3 rounded-md px-3 text-sm transition-colors {active(item.href)
					? 'bg-secondary font-medium text-foreground'
					: 'text-muted-foreground hover:bg-secondary/60 hover:text-foreground'}"
			>
				<item.icon class="size-4 shrink-0" />
				{#if !collapsed}
					<span class="truncate">{item.label}</span>
				{/if}
			</a>
		{/each}
	</nav>
</aside>
