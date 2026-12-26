<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import * as Empty from '$lib/components/ui/empty';
	import { apiRequest, authStore, type EpisodeShare } from '$lib/api/client.svelte';
	import { ensureActiveShare, isActiveShare } from '$lib/api/shares';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import Share2Icon from '@lucide/svelte/icons/share-2';
	import CopyIcon from '@lucide/svelte/icons/copy';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import LinkIcon from '@lucide/svelte/icons/link';

	let { episodeId }: { episodeId: number } = $props();
	const t = $derived(messages());
	const intlLocale = $derived(
		i18n.locale === 'ja'
			? 'ja-JP'
			: i18n.locale === 'zh-Hans'
				? 'zh-CN'
				: i18n.locale === 'zh-Hant'
					? 'zh-TW'
					: i18n.locale
	);

	let open = $state(false);
	let shares = $state.raw<EpisodeShare[]>([]);
	let loading = $state(false);
	let creating = $state(false);

	function shareUrl(share: EpisodeShare): string {
		return `${window.location.origin}${withBase(share.share_path)}`;
	}

	function formatExpires(seconds: number | null): string {
		if (seconds === null) return t.share.neverExpires;
		return new Intl.DateTimeFormat(intlLocale, {
			dateStyle: 'medium',
			timeStyle: 'short'
		}).format(new Date(seconds * 1000));
	}

	async function load() {
		if (!authStore.token) return;
		loading = true;
		try {
			shares = await apiRequest<EpisodeShare[]>(`/api/v1/episodes/${episodeId}/shares`);
		} catch {
			shares = [];
		} finally {
			loading = false;
		}
	}

	async function copy(share: EpisodeShare) {
		try {
			await navigator.clipboard.writeText(shareUrl(share));
			toast(t.share.copied);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	async function create() {
		creating = true;
		try {
			const existing = shares.find((item) => isActiveShare(item));
			if (existing) {
				await copy(existing);
				return;
			}
			const share = await ensureActiveShare(episodeId);
			if (!shares.some((item) => item.id === share.id)) {
				shares = [share, ...shares];
			}
			await copy(share);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			creating = false;
		}
	}

	async function revoke(share: EpisodeShare) {
		try {
			await apiRequest(`/api/v1/episodes/${episodeId}/shares/${share.id}`, { method: 'DELETE' });
			shares = shares.filter((item) => item.id !== share.id);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	function openDialog() {
		open = true;
		void load();
	}
</script>

<Dialog.Root bind:open>
	<Button variant="outline" size="sm" onclick={openDialog}>
		<Share2Icon data-icon="inline-start" />
		{t.share.button}
	</Button>
	<Dialog.Content class="sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title>{t.share.title}</Dialog.Title>
			<Dialog.Description>{t.share.description}</Dialog.Description>
		</Dialog.Header>

		<div class="flex min-w-0 flex-col gap-3">
			<Button size="sm" class="w-fit" disabled={creating} onclick={() => void create()}>
				<LinkIcon data-icon="inline-start" />
				{creating ? t.common.loading : t.share.create}
			</Button>

			{#if loading}
				<p class="text-sm text-muted-foreground">{t.common.loading}</p>
			{:else if shares.length === 0}
				<Empty.Root class="border-0 p-4">
					<Empty.Header>
						<Empty.Title>{t.share.empty}</Empty.Title>
					</Empty.Header>
				</Empty.Root>
			{:else}
				<div class="flex min-w-0 flex-col gap-2">
					{#each shares as share (share.id)}
						<div class="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3">
							<div class="flex items-start gap-2">
								<span class="min-w-0 flex-1 break-all font-mono text-xs leading-5">{shareUrl(share)}</span>
								<div class="flex shrink-0 items-center">
									<Button
										size="icon-sm"
										variant="ghost"
										aria-label={t.share.copy}
										onclick={() => void copy(share)}
									>
										<CopyIcon />
									</Button>
									<Button
										size="icon-sm"
										variant="ghost"
										aria-label={t.share.revoke}
										onclick={() => void revoke(share)}
									>
										<Trash2Icon />
									</Button>
								</div>
							</div>
							<span class="text-xs text-muted-foreground">
								{t.share.expires}: {formatExpires(share.expires_at)}
							</span>
						</div>
					{/each}
				</div>
			{/if}
		</div>
	</Dialog.Content>
</Dialog.Root>
