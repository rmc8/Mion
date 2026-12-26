<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, type Podcast, type PodcastPerson } from '$lib/api/client.svelte';
	import {
		followPerson,
		isPersonFollowed,
		unfollowPersonKey
	} from '$lib/stores/personFollows.svelte';
	import { personKey } from '$lib/utils/persons';

	let { podcast }: { podcast: Podcast } = $props();
	const t = $derived(messages());

	async function togglePersonFollow(person: PodcastPerson) {
		try {
			if (isPersonFollowed(person)) {
				await unfollowPersonKey(personKey(person.name, person.href));
				toast(t.hosts.unfollowed);
			} else {
				await followPerson(person);
				toast(t.hosts.followed);
			}
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}
</script>

{#if (podcast.live_items?.length ?? 0) > 0 || (podcast.persons?.length ?? 0) > 0 || (podcast.funding?.length ?? 0) > 0 || (podcast.value?.recipients.length ?? 0) > 0}
	<div class="flex max-w-2xl flex-col gap-3 text-xs text-muted-foreground">
		{#each podcast.live_items ?? [] as live (live.guid + (live.start ?? ''))}
			{#if live.status === 'live'}
				<div class="flex flex-wrap items-center gap-2 text-sm">
					<span class="size-2 shrink-0 rounded-full bg-destructive" aria-hidden="true"></span>
					<span class="font-medium text-foreground">{live.title ?? live.guid}</span>
					{#if live.content_link}
						<a
							href={live.content_link}
							target="_blank"
							rel="noopener noreferrer"
							class="text-xs underline decoration-primary/40 underline-offset-2 hover:text-foreground"
						>
							{t.common.play}
						</a>
					{/if}
				</div>
			{/if}
		{/each}
		{#if (podcast.persons?.length ?? 0) > 0}
			<div class="flex flex-col gap-1.5">
				<span>{t.local.hosts}</span>
				<ul class="flex max-w-sm flex-col gap-1">
					{#each podcast.persons ?? [] as person (person.name + (person.href ?? ''))}
						<li class="flex items-center gap-2">
							{#if person.href}
								<a
									href={person.href}
									target="_blank"
									rel="noopener noreferrer"
									class="truncate text-sm font-medium text-foreground hover:underline"
								>
									{person.name}
								</a>
							{:else}
								<span class="truncate text-sm font-medium text-foreground">{person.name}</span>
							{/if}
							{#if person.role}
								<span class="font-mono text-xs">{person.role}</span>
							{/if}
							<Button
								size="xs"
								variant={isPersonFollowed(person) ? 'ghost' : 'outline'}
								class="ms-auto"
								aria-pressed={isPersonFollowed(person)}
								onclick={() => void togglePersonFollow(person)}
							>
								{isPersonFollowed(person) ? t.hosts.following : t.hosts.follow}
							</Button>
						</li>
					{/each}
				</ul>
			</div>
		{/if}
		{#if (podcast.funding?.length ?? 0) > 0 || (podcast.value?.recipients.length ?? 0) > 0}
			<div class="flex flex-col gap-1.5">
				<span>{t.local.funding}</span>
				<div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
					{#each podcast.funding ?? [] as item (`${item.url}-${item.message ?? ''}`)}
						<a
							href={item.url}
							target="_blank"
							rel="noopener noreferrer"
							class="underline decoration-primary/40 underline-offset-2 hover:text-foreground"
						>
							{item.message || item.url}
						</a>
					{/each}
					{#each podcast.value?.recipients ?? [] as recipient (`${recipient.type ?? ''}-${recipient.address ?? ''}-${recipient.name ?? ''}`)}
						<span class="text-muted-foreground" title={recipient.address ?? undefined}>
							{recipient.name ?? recipient.address ?? ''}
						</span>
					{/each}
				</div>
			</div>
		{/if}
	</div>
{/if}
