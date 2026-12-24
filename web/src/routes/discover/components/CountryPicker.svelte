<script lang="ts">
	import * as Popover from '$lib/components/ui/popover';
	import * as Command from '$lib/components/ui/command';
	import { Button } from '$lib/components/ui/button';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { getCountryOptions } from '$lib/utils/countries';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ChevronsUpDownIcon from '@lucide/svelte/icons/chevrons-up-down';

	let { country, onSelect }: { country: string; onSelect: (code: string) => void } = $props();

	const t = $derived(messages());
	const countries = $derived(getCountryOptions(i18n.locale));
	const selectedCountry = $derived(countries.find((item) => item.code === country) ?? countries[0]);
	let countryOpen = $state(false);

	function select(code: string) {
		countryOpen = false;
		onSelect(code);
	}
</script>

<Popover.Root bind:open={countryOpen}>
	<Popover.Trigger>
		{#snippet child({ props })}
			<Button
				{...props}
				variant="outline"
				role="combobox"
				aria-expanded={countryOpen}
				aria-label={t.podcasts.country}
				class="w-full justify-between font-normal sm:w-52"
			>
				<span class="truncate">{selectedCountry?.label ?? country}</span>
				<ChevronsUpDownIcon data-icon="inline-end" />
			</Button>
		{/snippet}
	</Popover.Trigger>
	<Popover.Content align="start" class="w-64 p-0">
		<Command.Root>
			<Command.Input placeholder={t.podcasts.searchCountryPlaceholder} />
			<Command.List class="max-h-64">
				<Command.Empty>{t.podcasts.noCountriesFound}</Command.Empty>
				<Command.Group>
					{#each countries as item (item.code)}
						<Command.Item
							value={item.searchText}
							onSelect={() => select(item.code)}
							class="justify-between"
						>
							<span class="truncate">
								<span class="font-mono text-muted-foreground">{item.code}</span>
								<span class="mx-1 text-muted-foreground">·</span>
								<span>{item.name}</span>
							</span>
							{#if item.code === country}
								<CheckIcon />
							{/if}
						</Command.Item>
					{/each}
				</Command.Group>
			</Command.List>
		</Command.Root>
	</Popover.Content>
</Popover.Root>
