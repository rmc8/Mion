<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { messages } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import type { OnboardingStatus } from '$lib/api/client.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import CircleIcon from '@lucide/svelte/icons/circle';
	import XIcon from '@lucide/svelte/icons/x';

	let { status, onDismiss }: { status: OnboardingStatus; onDismiss: () => void } = $props();
	const t = $derived(messages());

	const steps = $derived([
		{
			done: status.steps.add_podcast,
			title: t.onboarding.stepAddPodcast,
			hint: t.onboarding.stepAddPodcastHint,
			href: withBase('/discover'),
			action: t.nav.discover
		},
		{
			done: status.steps.auto_download,
			title: t.onboarding.stepAutoDownload,
			hint: t.onboarding.stepAutoDownloadHint,
			href: withBase('/podcasts'),
			action: t.nav.podcasts
		},
		{
			done: status.steps.notifications,
			title: t.onboarding.stepNotifications,
			hint: t.onboarding.stepNotificationsHint,
			href: withBase('/settings?section=notifications'),
			action: t.nav.settings
		}
	]);
</script>

<Card.Root class="gap-4 p-4">
	<div class="flex items-start justify-between gap-3">
		<div class="flex flex-col gap-1">
			<h2 class="text-sm font-medium">{t.onboarding.title}</h2>
			<p class="text-xs text-muted-foreground">{t.onboarding.description}</p>
		</div>
		<Button
			size="icon-sm"
			variant="ghost"
			aria-label={t.common.cancel}
			title={t.common.cancel}
			onclick={onDismiss}
		>
			<XIcon />
		</Button>
	</div>
	<ol class="flex flex-col divide-y divide-border">
		{#each steps as step (step.title)}
			<li class="flex items-center justify-between gap-3 py-2.5">
				<div class="flex min-w-0 items-center gap-3">
					{#if step.done}
						<CheckIcon class="size-4 shrink-0 text-primary" />
					{:else}
						<CircleIcon class="size-4 shrink-0 text-muted-foreground" />
					{/if}
					<div class="flex min-w-0 flex-col">
						<span class="text-sm">{step.title}</span>
						<span class="text-xs text-muted-foreground">{step.hint}</span>
					</div>
				</div>
				{#if !step.done}
					<Button href={step.href} size="sm" variant="outline">{step.action}</Button>
				{/if}
			</li>
		{/each}
	</ol>
</Card.Root>
