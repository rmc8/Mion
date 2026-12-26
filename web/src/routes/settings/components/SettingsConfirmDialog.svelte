<script lang="ts">
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';

	let {
		open,
		title,
		confirmLabel,
		loading = false,
		onConfirm,
		onCancel
	}: {
		open: boolean;
		title: string;
		confirmLabel: string;
		loading?: boolean;
		onConfirm: () => void | Promise<void>;
		onCancel: () => void;
	} = $props();

	const t = $derived(messages());
</script>

<Dialog.Root {open} onOpenChange={(next) => !next && onCancel()}>
	<Dialog.Content class="sm:max-w-sm">
		<Dialog.Header>
			<Dialog.Title>{title}</Dialog.Title>
		</Dialog.Header>
		<Dialog.Footer>
			<Button variant="outline" onclick={onCancel}>{t.common.cancel}</Button>
			<Button variant="destructive" disabled={loading} onclick={() => void onConfirm()}>
				{confirmLabel}
			</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
