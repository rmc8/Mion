<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Card from '$lib/components/ui/card';
	import * as Select from '$lib/components/ui/select';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import { Slider } from '$lib/components/ui/slider';
	import { apiRequest, authStore } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import { AUDIO_QUALITIES, type AudioQuality } from '$lib/stores/player-logic';
	import {
		player,
		setAudioQuality,
		setAutoCompleteRemaining,
		setDefaultSkipIntroOutro,
		setSkipSeconds,
		setSpeed,
		toggleAutoPlay,
		toggleShowRemaining,
		toggleSkipAds,
		toggleTrimSilence,
		toggleVoiceBoost
	} from '$lib/stores/player.svelte';

	const t = $derived(messages());
	const skipChoices = [5, 10, 15, 30, 45, 60];
	const completeChoices = [15, 30, 60];

	let transcodeEnabled = $state(false);
	let capabilitiesLoaded = $state(false);
	const qualityOptions = $derived<AudioQuality[]>(
		transcodeEnabled ? [...AUDIO_QUALITIES] : ['original']
	);
	const qualityLabels = $derived<Record<AudioQuality, string>>({
		original: t.settings.audioQualityOriginal,
		smooth: t.settings.audioQualitySmooth,
		standard: t.settings.audioQualityStandard,
		high: t.settings.audioQualityHigh
	});

	onMount(() => {
		if (!authStore.token) return;
		void (async () => {
			try {
				const capabilities = await apiRequest<{ transcode_enabled: boolean }>(
					'/api/v1/media/capabilities'
				);
				transcodeEnabled = Boolean(capabilities.transcode_enabled);
				if (!transcodeEnabled && player.audioQuality !== 'original') {
					setAudioQuality('original');
				}
			} catch {
				// keep the quality selector on original when capabilities cannot be loaded
			} finally {
				capabilitiesLoaded = true;
			}
		})();
	});
</script>

<section class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{t.settings.sectionPlayback}</h2>
	<Card.Root class="gap-0 divide-y divide-border py-0">
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
			<span class="text-sm font-medium">{t.settings.playbackSpeed}</span>
			<div class="flex w-full flex-col gap-1.5 sm:w-80">
				<div class="flex items-center gap-3">
					<Slider
						type="single"
						min={0.5}
						max={3}
						step={0.05}
						value={player.speed}
						onValueChange={(value) => {
							if (typeof value === 'number') setSpeed(value);
						}}
						aria-label={t.settings.playbackSpeed}
						class="flex-1"
					/>
					<span class="w-12 shrink-0 text-end font-mono text-sm tabular-nums">
						{player.speed.toFixed(2).replace(/\.?0+$/, '')}x
					</span>
				</div>
				<div class="flex items-center justify-between font-mono text-xs text-muted-foreground">
					<span>0.5x</span>
					<span>3x</span>
				</div>
			</div>
		</div>

		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
			<div class="flex flex-col gap-1">
				<span class="text-sm font-medium">{t.settings.audioQuality}</span>
				{#if capabilitiesLoaded && !transcodeEnabled}
					<span class="text-xs text-muted-foreground">{t.settings.audioQualityServerDisabled}</span>
				{/if}
			</div>
			<Select.Root
				type="single"
				value={player.audioQuality}
				onValueChange={(value) => {
					const quality = qualityOptions.find((item) => item === value);
					if (quality) setAudioQuality(quality);
				}}
			>
				<Select.Trigger class="w-full sm:w-56">
					{qualityLabels[player.audioQuality] ?? player.audioQuality}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each qualityOptions as quality (quality)}
							<Select.Item value={quality} label={qualityLabels[quality]} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>

		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
			<span class="text-sm font-medium">{t.settings.skipBackForward}</span>
			<div class="flex items-center gap-2 sm:justify-end">
				<Select.Root
					type="single"
					value={String(player.skipBackSeconds)}
					onValueChange={(v) => setSkipSeconds(Number(v), player.skipForwardSeconds)}
				>
					<Select.Trigger class="w-24 font-mono tabular-nums">-{player.skipBackSeconds}s</Select.Trigger>
					<Select.Content>
						<Select.Group>
							{#each skipChoices as sec (sec)}
								<Select.Item value={String(sec)} label={`-${sec}s`} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>
				<Select.Root
					type="single"
					value={String(player.skipForwardSeconds)}
					onValueChange={(v) => setSkipSeconds(player.skipBackSeconds, Number(v))}
				>
					<Select.Trigger class="w-24 font-mono tabular-nums">+{player.skipForwardSeconds}s</Select.Trigger>
					<Select.Content>
						<Select.Group>
							{#each skipChoices as sec (sec)}
								<Select.Item value={String(sec)} label={`+${sec}s`} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>
			</div>
		</div>

		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
			<span class="text-sm font-medium">{t.settings.autoCompleteRemaining}</span>
			<ToggleGroup.Root
				type="single"
				variant="outline"
				size="sm"
				value={String(player.autoCompleteRemainingSeconds)}
				onValueChange={(v) => {
					if (v) setAutoCompleteRemaining(Number(v));
				}}
			>
				{#each completeChoices as sec (sec)}
					<ToggleGroup.Item value={String(sec)} class="font-mono tabular-nums">
						{sec}s
					</ToggleGroup.Item>
				{/each}
			</ToggleGroup.Root>
		</div>

		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
			<span class="text-sm font-medium">{t.settings.defaultSkipIntroOutro}</span>
			<div class="flex items-center gap-2 sm:justify-end">
				<Input
					type="number"
					min="0"
					max="600"
					class="w-24 font-mono tabular-nums"
					value={player.defaultSkipIntroSeconds}
					onchange={(e) =>
						setDefaultSkipIntroOutro(
							Number((e.currentTarget as HTMLInputElement).value) || 0,
							player.defaultSkipOutroSeconds
						)}
					aria-label={t.podcasts.skipIntro}
				/>
				<Input
					type="number"
					min="0"
					max="600"
					class="w-24 font-mono tabular-nums"
					value={player.defaultSkipOutroSeconds}
					onchange={(e) =>
						setDefaultSkipIntroOutro(
							player.defaultSkipIntroSeconds,
							Number((e.currentTarget as HTMLInputElement).value) || 0
						)}
					aria-label={t.podcasts.skipOutro}
				/>
			</div>
		</div>

		<div class="flex items-center justify-between gap-4 px-4 py-3">
			<span class="text-sm font-medium">{t.settings.skipAds}</span>
			<Switch checked={player.skipAds} onCheckedChange={toggleSkipAds} />
		</div>

		<div class="flex items-center justify-between gap-4 px-4 py-3">
			<span class="text-sm font-medium">{t.settings.autoPlayNext}</span>
			<Switch checked={player.autoPlay} onCheckedChange={toggleAutoPlay} />
		</div>

		<div class="flex items-center justify-between gap-4 px-4 py-3">
			<span class="text-sm font-medium">{t.player.voiceBoost}</span>
			<Switch
				checked={player.voiceBoost}
				onCheckedChange={() => {
					if (!toggleVoiceBoost()) {
						toast(t.player.voiceBoostRequiresLocal);
					}
				}}
			/>
		</div>

		<div class="flex items-center justify-between gap-4 px-4 py-3">
			<span class="text-sm font-medium">{t.settings.skipSilence}</span>
			<Switch checked={player.trimSilence} onCheckedChange={toggleTrimSilence} />
		</div>

		<div class="flex items-center justify-between gap-4 px-4 py-3">
			<span class="text-sm font-medium">{t.queue.remaining}</span>
			<Switch checked={player.showRemaining} onCheckedChange={toggleShowRemaining} />
		</div>
	</Card.Root>
</section>
