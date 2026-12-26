import type { Component } from 'svelte';
import BarChart3Icon from '@lucide/svelte/icons/chart-column';
import BookOpenIcon from '@lucide/svelte/icons/book-open';
import BookmarkIcon from '@lucide/svelte/icons/bookmark';
import ClockIcon from '@lucide/svelte/icons/clock';
import CompassIcon from '@lucide/svelte/icons/compass';
import HeadphonesIcon from '@lucide/svelte/icons/headphones';
import HouseIcon from '@lucide/svelte/icons/house';
import ListMusicIcon from '@lucide/svelte/icons/list-music';
import ListVideoIcon from '@lucide/svelte/icons/list-video';
import SettingsIcon from '@lucide/svelte/icons/settings';
import UserIcon from '@lucide/svelte/icons/circle-user';
import type { Messages } from '$lib/i18n/messages/en';

export interface NavItem {
	href: string;
	label: string;
	icon: Component;
}

export function buildNavItems(t: Messages): NavItem[] {
	return [
		{ href: '/podcasts', label: t.nav.podcasts, icon: HeadphonesIcon },
		{ href: '/discover', label: t.nav.discover, icon: CompassIcon },
		{ href: '/history', label: t.nav.history, icon: ClockIcon },
		{ href: '/stash', label: t.nav.stash, icon: BookOpenIcon },
		{ href: '/hosts', label: t.nav.hosts, icon: UserIcon },
		{ href: '/bookmarks', label: t.nav.bookmarks, icon: BookmarkIcon },
		{ href: '/queue', label: t.nav.queue, icon: ListMusicIcon },
		{ href: '/playlists', label: t.nav.playlists, icon: ListVideoIcon },
		{ href: '/stats', label: t.nav.stats, icon: BarChart3Icon }
	];
}

export function buildMobileTabs(t: Messages): NavItem[] {
	return [
		{ href: '/', label: t.nav.home, icon: HouseIcon },
		{ href: '/podcasts', label: t.nav.podcasts, icon: HeadphonesIcon },
		{ href: '/discover', label: t.nav.discover, icon: CompassIcon },
		{ href: '/queue', label: t.nav.queue, icon: ListMusicIcon },
		{ href: '/settings', label: t.nav.settings, icon: SettingsIcon }
	];
}

export { isNavActive } from './navigation-logic';
