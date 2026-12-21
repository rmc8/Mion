<script lang="ts">
	import '../app.css';
	import { Separator } from '$lib/components/ui/separator';

	let { children } = $props();
</script>

<div class="flex min-h-screen flex-col">
	<header class="sticky top-0 z-10 bg-background/95 backdrop-blur">
		<div class="mx-auto flex h-14 max-w-6xl items-center justify-between gap-4 px-4">
			<a class="inline-flex items-center gap-2 font-semibold tracking-tight" href="/">
				<img class="brand-logo size-6" src="/mion.svg" alt="" width="24" height="24" />
				<span>Mion</span>
			</a>

			<nav class="flex items-center gap-4 text-sm text-muted-foreground">
				<a class="transition-colors hover:text-foreground" href="/podcasts">Podcasts</a>
				<a class="transition-colors hover:text-foreground" href="/playlists">Playlists</a>
				<a class="transition-colors hover:text-foreground" href="/queue">Queue</a>
				<a class="transition-colors hover:text-foreground" href="/settings">Settings</a>
			</nav>
		</div>
		<Separator />
	</header>

	<main class="mx-auto w-full max-w-6xl flex-1 px-4 pt-6 pb-20">
		{@render children()}
	</main>

	<footer class="fixed inset-x-0 bottom-0 bg-background/95 backdrop-blur">
		<Separator />
		<div class="mx-auto flex h-14 max-w-6xl items-center justify-between px-4 text-sm text-muted-foreground">
			<span>Player ready</span>
		</div>
	</footer>
</div>

<style>
	@media (prefers-color-scheme: dark) {
		.brand-logo {
			filter: invert(1);
		}
	}
</style>
