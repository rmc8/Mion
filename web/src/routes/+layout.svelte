<script lang="ts">
	import '../app.css';
	let { children } = $props();
</script>

<div class="shell">
	<header class="topbar">
		<a class="brand" href="/">
			<img class="brand-logo" src="/mion.svg" alt="" width="24" height="24" />
			<span>Mion</span>
		</a>
		<nav>
			<a href="/podcasts">Podcasts</a>
			<a href="/playlists">Playlists</a>
			<a href="/queue">Queue</a>
			<a href="/settings">Settings</a>
		</nav>
	</header>

	<main class="content">
		{@render children()}
	</main>

	<footer class="player-bar">
		<span>Player ready</span>
	</footer>
</div>

<style>
	.shell {
		min-height: 100vh;
		display: flex;
		flex-direction: column;
	}

	.topbar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 0.75rem 1.25rem;
		border-bottom: 1px solid color-mix(in srgb, currentColor 14%, transparent);
	}

	.brand {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		font-weight: 700;
		text-decoration: none;
		color: inherit;
	}

	@media (prefers-color-scheme: dark) {
		.brand-logo {
			filter: invert(1);
		}
	}

	nav {
		display: flex;
		gap: 1rem;
	}

	nav a {
		text-decoration: none;
		color: inherit;
		opacity: 0.8;
	}

	nav a:hover {
		opacity: 1;
	}

	.content {
		flex: 1;
		padding: 1.5rem 1.25rem 5rem;
	}

	.player-bar {
		position: fixed;
		inset-inline: 0;
		bottom: 0;
		padding: 0.75rem 1.25rem;
		border-top: 1px solid color-mix(in srgb, currentColor 14%, transparent);
		background: Canvas;
		font-size: 0.9rem;
	}
</style>
