<script lang="ts">
	import type { Snippet } from 'svelte';
	import { cn } from '$lib/utils';

	let {
		text,
		class: className = '',
		children
	}: {
		text: string;
		class?: string;
		children: Snippet;
	} = $props();

	let containerEl = $state<HTMLDivElement | null>(null);
	let textEl = $state<HTMLSpanElement | null>(null);
	let overflowPx = $state(0);

	function measure() {
		if (!containerEl || !textEl) return;
		const diff = textEl.scrollWidth - containerEl.clientWidth;
		overflowPx = diff > 2 ? Math.ceil(diff) : 0;
	}

	$effect(() => {
		void text;
		measure();
		if (!containerEl) return;
		const observer = new ResizeObserver(measure);
		observer.observe(containerEl);
		return () => observer.disconnect();
	});

	const durationSec = $derived(Math.max(12, Math.min(48, overflowPx / 16 + 8)));
</script>

<div
	bind:this={containerEl}
	class={cn('marquee-viewport w-full overflow-hidden', overflowPx > 0 && 'marquee-fade', className)}
>
	<span
		bind:this={textEl}
		class={cn('inline-block whitespace-nowrap', overflowPx > 0 && 'marquee-animate')}
		style={overflowPx > 0
			? `--marquee-offset: -${overflowPx}px; --marquee-duration: ${durationSec}s;`
			: undefined}
	>
		{@render children()}
	</span>
</div>

<style>
	.marquee-fade {
		mask-image: linear-gradient(to right, transparent, black 24px, black calc(100% - 24px), transparent);
		-webkit-mask-image: linear-gradient(
			to right,
			transparent,
			black 24px,
			black calc(100% - 24px),
			transparent
		);
	}

	@keyframes mion-marquee {
		0%,
		18% {
			transform: translateX(0);
		}
		48%,
		68% {
			transform: translateX(var(--marquee-offset));
		}
		98%,
		100% {
			transform: translateX(0);
		}
	}

	.marquee-animate {
		animation: mion-marquee var(--marquee-duration) ease-in-out infinite;
	}

	@media (prefers-reduced-motion: reduce) {
		.marquee-animate {
			animation: none;
		}
		.marquee-viewport {
			text-overflow: ellipsis;
		}
		.marquee-fade {
			mask-image: none;
			-webkit-mask-image: none;
		}
	}
</style>
