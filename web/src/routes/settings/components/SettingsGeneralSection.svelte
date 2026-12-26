<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import * as Field from '$lib/components/ui/field';
	import { Input } from '$lib/components/ui/input';
	import { cn } from '$lib/utils';
	import { i18n, LOCALES, messages, setLocale } from '$lib/i18n/index.svelte';
	import { parseDensity, parseFont, parseRadius, parseScale, parseThemeMode } from '$lib/theme-logic';
	import {
		applyAccent,
		applyCustomAccent,
		applyDensity,
		applyFont,
		applyRadius,
		applyScale,
		applyTheme,
		applyThemePreset,
		deleteThemePreset,
		saveThemePreset,
		THEME_ACCENTS,
		THEME_DENSITIES,
		THEME_FONTS,
		THEME_RADII,
		THEME_SCALES,
		themePresets,
		themeState,
		type ThemeAccent,
		type ThemeDensity,
		type ThemeFont,
		type ThemeMode,
		type ThemeRadius,
		type ThemeScale
	} from '$lib/theme.svelte';
	import CheckIcon from '@lucide/svelte/icons/check';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PlusIcon from '@lucide/svelte/icons/plus';

	const t = $derived(messages());

	const themes: { mode: ThemeMode; label: string }[] = $derived([
		{ mode: 'light', label: t.settings.themeLight },
		{ mode: 'dark', label: t.settings.themeDark },
		{ mode: 'system', label: t.settings.themeSystem }
	]);
	const accentLabels: Record<ThemeAccent, string> = $derived({
		neutral: t.settings.accentNeutral,
		rose: t.settings.accentRose,
		orange: t.settings.accentOrange,
		yellow: t.settings.accentYellow,
		lime: t.settings.accentLime,
		green: t.settings.accentGreen,
		teal: t.settings.accentTeal,
		blue: t.settings.accentBlue,
		indigo: t.settings.accentIndigo,
		purple: t.settings.accentPurple,
		custom: t.settings.accentCustom
	});
	const accentSwatchColors: Record<Exclude<ThemeAccent, 'custom'>, string> = {
		neutral: '#525252',
		rose: '#e11d48',
		orange: '#ea580c',
		yellow: '#ca8a04',
		lime: '#65a30d',
		green: '#16a34a',
		teal: '#0d9488',
		blue: '#3b82f6',
		indigo: '#4f46e5',
		purple: '#9333ea'
	};
	const accents = $derived(
		THEME_ACCENTS.map((accent) => ({
			accent,
			label: accentLabels[accent],
			color: accent === 'custom' ? themeState.customColor : accentSwatchColors[accent]
		}))
	);
	const densityLabels: Record<ThemeDensity, string> = $derived({
		comfortable: t.settings.densityComfortable,
		compact: t.settings.densityCompact
	});
	const densities = $derived(THEME_DENSITIES.map((density) => ({ density, label: densityLabels[density] })));
	const fontLabels: Record<ThemeFont, string> = $derived({
		sans: t.settings.fontSans,
		system: t.settings.fontSystem,
		serif: t.settings.fontSerif,
		mono: t.settings.fontMono
	});
	const fonts = $derived(THEME_FONTS.map((font) => ({ font, label: fontLabels[font] })));
	const radiusLabels: Record<ThemeRadius, string> = $derived({
		default: t.settings.radiusDefault,
		rounded: t.settings.radiusRounded,
		square: t.settings.radiusSquare
	});
	const radii = $derived(THEME_RADII.map((radius) => ({ radius, label: radiusLabels[radius] })));
	const scaleLabels: Record<ThemeScale, string> = $derived({
		small: t.settings.scaleSmall,
		default: t.settings.scaleDefault,
		large: t.settings.scaleLarge
	});
	const scales = $derived(THEME_SCALES.map((scale) => ({ scale, label: scaleLabels[scale] })));
	let presetName = $state('');
	const currentLocaleLabel = $derived(
		LOCALES.find((l) => l.code === i18n.locale)?.label ?? i18n.locale
	);
</script>

<section class="flex flex-col gap-4">
	<div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_17rem]">
		<Card.Root class="gap-0 divide-y divide-border py-0">
			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				<span class="text-sm font-medium">{t.settings.appearance}</span>
				<ToggleGroup.Root
					type="single"
					variant="outline"
					size="sm"
					value={themeState.mode}
					onValueChange={(value) => {
						if (value) applyTheme(parseThemeMode(value));
					}}
					aria-label={t.settings.appearance}
				>
					{#each themes as item (item.mode)}
						<ToggleGroup.Item value={item.mode}>{item.label}</ToggleGroup.Item>
					{/each}
				</ToggleGroup.Root>
			</div>

			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				<span class="text-sm font-medium">{t.settings.accent}</span>
				<div class="flex flex-wrap items-center gap-2">
					<div class="flex flex-wrap items-center gap-1.5" role="group" aria-label={t.settings.accent}>
						{#each accents as item (item.accent)}
							<button
								type="button"
								class={cn(
									'relative flex size-7 items-center justify-center rounded-full border border-border transition-shadow focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
									themeState.accent === item.accent
										? 'ring-2 ring-foreground ring-offset-2 ring-offset-background'
										: 'hover:ring-2 hover:ring-ring/40 hover:ring-offset-2 hover:ring-offset-background'
								)}
								style={`background-color: ${item.color}`}
								aria-label={item.label}
								title={item.label}
								aria-pressed={themeState.accent === item.accent}
								onclick={() => applyAccent(item.accent)}
							>
								{#if themeState.accent === item.accent}
									<CheckIcon class="size-4 text-white drop-shadow" />
								{:else if item.accent === 'custom'}
									<PlusIcon class="size-3.5 text-white drop-shadow" />
								{/if}
							</button>
						{/each}
					</div>
					{#if themeState.accent === 'custom'}
						<Input
							type="color"
							class="h-8 w-14 cursor-pointer p-1"
							value={themeState.customColor}
							oninput={(event) => applyCustomAccent(event.currentTarget.value)}
							aria-label={t.settings.accentCustom}
						/>
					{/if}
				</div>
			</div>

			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				<span class="text-sm font-medium">{t.settings.density}</span>
				<ToggleGroup.Root
					type="single"
					variant="outline"
					size="sm"
					value={themeState.density}
					onValueChange={(value) => {
						if (value) applyDensity(parseDensity(value));
					}}
					aria-label={t.settings.density}
				>
					{#each densities as item (item.density)}
						<ToggleGroup.Item value={item.density}>{item.label}</ToggleGroup.Item>
					{/each}
				</ToggleGroup.Root>
			</div>

			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				<span class="text-sm font-medium">{t.settings.fontFamily}</span>
				<ToggleGroup.Root
					type="single"
					variant="outline"
					size="sm"
					value={themeState.font}
					onValueChange={(value) => {
						if (value) applyFont(parseFont(value));
					}}
					aria-label={t.settings.fontFamily}
				>
					{#each fonts as item (item.font)}
						<ToggleGroup.Item value={item.font}>{item.label}</ToggleGroup.Item>
					{/each}
				</ToggleGroup.Root>
			</div>

			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				<span class="text-sm font-medium">{t.settings.cornerRadius}</span>
				<ToggleGroup.Root
					type="single"
					variant="outline"
					size="sm"
					value={themeState.radius}
					onValueChange={(value) => {
						if (value) applyRadius(parseRadius(value));
					}}
					aria-label={t.settings.cornerRadius}
				>
					{#each radii as item (item.radius)}
						<ToggleGroup.Item value={item.radius}>{item.label}</ToggleGroup.Item>
					{/each}
				</ToggleGroup.Root>
			</div>

			<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
				<span class="text-sm font-medium">{t.settings.fontScale}</span>
				<ToggleGroup.Root
					type="single"
					variant="outline"
					size="sm"
					value={themeState.scale}
					onValueChange={(value) => {
						if (value) applyScale(parseScale(value));
					}}
					aria-label={t.settings.fontScale}
				>
					{#each scales as item (item.scale)}
						<ToggleGroup.Item value={item.scale}>{item.label}</ToggleGroup.Item>
					{/each}
				</ToggleGroup.Root>
			</div>
		</Card.Root>

		<Card.Root
			class="gap-3 self-start p-4 lg:sticky lg:top-20"
			aria-hidden="true"
		>
			<span class="text-xs text-muted-foreground">{t.player.preview}</span>
			<div class="flex items-center gap-3">
				<div class="flex size-12 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground">
					<PlayIcon class="size-4" />
				</div>
				<div class="min-w-0">
					<p class="truncate text-sm font-medium">
						{t.episode.episodeNumber} 42
					</p>
					<p class="truncate text-xs text-muted-foreground">Mion</p>
				</div>
			</div>
			<div class="flex h-6 items-center gap-1">
				{#each [8, 12, 16, 24, 16, 12, 8, 12, 8] as height, index (index)}
					<span
						class={cn(
							'w-1 rounded-full',
							index === 3 ? 'bg-primary' : 'bg-muted-foreground/25'
						)}
						style={`height: ${height}px`}
					></span>
				{/each}
			</div>
			<div class="h-1 rounded-full bg-muted">
				<div class="h-1 w-1/3 rounded-full bg-primary"></div>
			</div>
			<div class="flex items-center justify-between gap-3">
				<span class="font-mono text-xs tabular-nums text-muted-foreground">
					12:34 / 48:20
				</span>
				<div class="flex items-center gap-1.5">
					<span class="rounded border border-border px-1.5 py-0.5 font-mono text-xs tabular-nums">
						1x
					</span>
					<span class="flex size-7 items-center justify-center rounded-full bg-primary text-primary-foreground">
						<PlayIcon class="size-3" />
					</span>
				</div>
			</div>
		</Card.Root>
	</div>

	<Card.Root class="gap-0 py-0">
		<Card.Header class="border-b px-4 py-3">
			<Card.Title class="text-sm">{t.settings.themePresets}</Card.Title>
		</Card.Header>
		<Card.Content class="flex flex-col gap-3 p-4">
			<form
				onsubmit={(event) => {
					event.preventDefault();
					if (!saveThemePreset(presetName)) return;
					presetName = '';
					toast(t.settings.presetSaved);
				}}
			>
				<Field.FieldGroup>
					<Field.Field orientation="horizontal" class="gap-2">
						<Field.FieldLabel for="preset-name" class="sr-only">
							{t.settings.presetNamePlaceholder}
						</Field.FieldLabel>
						<Input
							id="preset-name"
							value={presetName}
							oninput={(event) => (presetName = event.currentTarget.value)}
							placeholder={t.settings.presetNamePlaceholder}
							class="w-52"
							maxlength={40}
						/>
						<Button type="submit" size="sm" variant="outline">{t.settings.savePreset}</Button>
					</Field.Field>
				</Field.FieldGroup>
			</form>
			{#if themePresets.length === 0}
				<p class="text-xs text-muted-foreground">{t.settings.presetEmpty}</p>
			{:else}
				<ul class="divide-y divide-border rounded-md border border-border">
					{#each themePresets as preset (preset.id)}
						<li class="flex items-center justify-between gap-3 px-3 py-2">
							<span class="truncate text-sm">{preset.name}</span>
							<div class="flex shrink-0 items-center gap-1">
								<Button size="sm" variant="ghost" onclick={() => applyThemePreset(preset.id)}>
									{t.settings.applyPreset}
								</Button>
								<Button size="sm" variant="ghost" onclick={() => deleteThemePreset(preset.id)}>
									{t.settings.deletePreset}
								</Button>
							</div>
						</li>
					{/each}
				</ul>
			{/if}
		</Card.Content>
	</Card.Root>

	<Card.Root class="flex-row items-center justify-between gap-4 px-4 py-3">
		<span class="text-sm font-medium">{t.settings.language}</span>
		<Select.Root
			type="single"
			value={i18n.locale}
			onValueChange={(value) => {
				const locale = LOCALES.find((item) => item.code === value);
				if (locale) void setLocale(locale.code);
			}}
		>
			<Select.Trigger class="w-52" aria-label={t.settings.language}>
				{currentLocaleLabel}
			</Select.Trigger>
			<Select.Content>
				<Select.Group>
					{#each LOCALES as locale (locale.code)}
						<Select.Item value={locale.code} label={locale.label} />
					{/each}
				</Select.Group>
			</Select.Content>
		</Select.Root>
	</Card.Root>
</section>
