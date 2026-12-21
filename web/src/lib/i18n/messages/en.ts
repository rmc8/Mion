export const en = {
	nav: {
		home: 'Home',
		podcasts: 'Podcasts',
		queue: 'Queue',
		playlists: 'Playlists',
		stats: 'Stats',
		settings: 'Settings'
	},
	common: {
		loading: 'Loading…',
		save: 'Save',
		cancel: 'Cancel',
		delete: 'Delete',
		add: 'Add',
		refresh: 'Refresh',
		play: 'Play',
		pause: 'Pause',
		retry: 'Retry',
		unknown: 'Unknown',
		episodes: 'episodes',
		minutes: 'min'
	},
	auth: {
		setupTitle: 'Initial setup',
		setupDescription: 'Create the first administrator account for this Mion server',
		loginTitle: 'Sign in',
		loginDescription: 'Sign in with your Mion account',
		name: 'Name',
		email: 'Email',
		password: 'Password',
		deviceName: 'Device name',
		createAdmin: 'Create admin account',
		signIn: 'Sign in',
		signOut: 'Sign out',
		signedInAs: 'Signed in as',
		notSignedIn: 'Not signed in'
	},
	home: {
		subtitle: 'Self-hosted podcast server',
		backendStatus: 'Backend status',
		connected: 'Connected',
		unavailable: 'Unavailable',
		recentEpisodes: 'Recent episodes',
		noEpisodes: 'No episodes yet. Subscribe to a podcast RSS feed to get started',
		playNext: 'Play next',
		addToQueue: 'Add to queue',
		download: 'Download',
		downloaded: 'Downloaded'
	},
	podcasts: {
		title: 'Podcasts',
		subtitle: 'Subscribed shows and RSS feeds',
		addPlaceholder: 'https://example.com/feed.xml',
		addButton: 'Subscribe',
		refreshAll: 'Refresh',
		unsubscribe: 'Unsubscribe',
		empty: 'No podcasts subscribed yet',
		feedError: 'Feed error'
	},
	queue: {
		title: 'Queue',
		subtitle: 'Stacked continuous playback list',
		autoPlay: 'Auto-play next',
		clear: 'Clear queue',
		remaining: 'Remaining',
		empty: 'Queue is empty. Add episodes to play continuously',
		moveUp: 'Move up',
		moveDown: 'Move down',
		remove: 'Remove'
	},
	playlists: {
		title: 'Playlists',
		subtitle: 'Curated lists you can enqueue for continuous playback',
		namePlaceholder: 'New playlist name',
		create: 'Create',
		enqueueAll: 'Queue all',
		empty: 'No playlists yet'
	},
	stats: {
		title: 'Stats',
		subtitle: 'Listening time, activity heatmap, and show breakdown',
		empty: 'No listening records yet',
		totalTime: 'Total listening time',
		sessions: 'Sessions',
		avgSession: 'Average session',
		last7Days: 'Last 7 days',
		activity: 'Listening activity',
		yearSummary: 'Year summary',
		activeDays: 'Active days',
		longestStreak: 'Longest streak',
		completedEpisodes: 'Completed episodes',
		bestMonth: 'Best month',
		topPodcast: 'Top podcast',
		timeSaved: 'Time saved',
		speedSaved: 'Speed',
		skipSaved: 'Skip',
		topPodcasts: 'Top podcasts',
		share: 'Show share',
		weekdays: 'By weekday',
		recentSessions: 'Recent sessions',
		days: 'days',
		tableShow: 'Show',
		tableEpisode: 'Episode',
		tableDuration: 'Duration',
		tableClient: 'Client'
	},
	settings: {
		title: 'Settings',
		subtitle: 'Appearance, language, and API keys',
		appearance: 'Appearance',
		themeLight: 'Light',
		themeDark: 'Dark',
		themeSystem: 'System',
		language: 'Language',
		apiKeys: 'API keys',
		apiKeysDescription: 'Create tokens for mobile apps or external clients (shown once)',
		keyNamePlaceholder: 'Device or app name',
		createKey: 'Create key',
		copyOnceNotice: 'Copy this key now. It will not be shown again',
		revoke: 'Revoke',
		revoked: 'Revoked',
		noKeys: 'No API keys yet',
		storage: 'Storage usage',
		totalUsed: 'Total used'
	},
	player: {
		ready: 'Player ready',
		autoPlay: 'Auto',
		speed: 'Speed'
	},
	errors: {
		UNAUTHORIZED: 'Authentication required',
		FORBIDDEN: 'You do not have permission for this action',
		NOT_FOUND: 'Resource not found',
		CONFLICT: 'Conflict with existing data',
		BAD_REQUEST: 'Invalid request',
		INVALID_FEED: 'Could not parse the RSS feed',
		FEED_FETCH_FAILED: 'Could not reach the RSS feed',
		DOWNLOAD_FAILED: 'Could not download episode media',
		DOWNLOAD_REJECTED: 'Media download was rejected',
		NETWORK_ERROR: 'Network error'
	}
} as const;

type DeepString<T> = {
	[K in keyof T]: T[K] extends string ? string : DeepString<T[K]>;
};

export type Messages = DeepString<typeof en>;
