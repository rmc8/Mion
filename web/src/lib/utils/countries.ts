export interface CountryOption {
	code: string;
	name: string;
	enName: string;
	label: string;
	searchText: string;
}

const PRIORITY_CODES = [
	'JP', 'US', 'GB', 'DE', 'FR', 'ES', 'KR', 'TW',
	'CA', 'AU', 'IT', 'NL', 'SE', 'CH', 'BR', 'MX', 'IN', 'SG', 'HK', 'CN'
];

// Broad ISO 3166-1 alpha-2 storefront coverage for Apple Podcasts / iTunes Search API.
const ALL_COUNTRY_CODES = [
	'AE', 'AF', 'AG', 'AI', 'AL', 'AM', 'AO', 'AR', 'AT', 'AU', 'AZ',
	'BA', 'BB', 'BD', 'BE', 'BF', 'BG', 'BH', 'BJ', 'BM', 'BN', 'BO', 'BR', 'BS', 'BT', 'BW', 'BY', 'BZ',
	'CA', 'CD', 'CG', 'CH', 'CI', 'CL', 'CM', 'CN', 'CO', 'CR', 'CV', 'CY', 'CZ',
	'DE', 'DK', 'DM', 'DO', 'DZ',
	'EC', 'EE', 'EG', 'ES', 'ET',
	'FI', 'FJ', 'FM', 'FR',
	'GA', 'GB', 'GD', 'GE', 'GH', 'GM', 'GR', 'GT', 'GW', 'GY',
	'HK', 'HN', 'HR', 'HU',
	'ID', 'IE', 'IL', 'IN', 'IQ', 'IS', 'IT',
	'JM', 'JO', 'JP',
	'KE', 'KG', 'KH', 'KN', 'KR', 'KW', 'KY', 'KZ',
	'LA', 'LB', 'LC', 'LK', 'LR', 'LT', 'LU', 'LV', 'LY',
	'MA', 'MD', 'ME', 'MG', 'MK', 'ML', 'MM', 'MN', 'MO', 'MR', 'MS', 'MT', 'MU', 'MV', 'MW', 'MX', 'MY', 'MZ',
	'NA', 'NE', 'NG', 'NI', 'NL', 'NO', 'NP', 'NR', 'NZ',
	'OM',
	'PA', 'PE', 'PG', 'PH', 'PK', 'PL', 'PT', 'PW', 'PY',
	'QA',
	'RO', 'RS', 'RU', 'RW',
	'SA', 'SB', 'SC', 'SE', 'SG', 'SI', 'SK', 'SL', 'SN', 'SR', 'ST', 'SV', 'SZ',
	'TC', 'TD', 'TH', 'TJ', 'TM', 'TN', 'TO', 'TR', 'TT', 'TW', 'TZ',
	'UA', 'UG', 'US', 'UY', 'UZ',
	'VC', 'VE', 'VG', 'VN', 'VU',
	'WS',
	'XK',
	'YE',
	'ZA', 'ZM', 'ZW'
];

const UNIQUE_CODES = [...new Set([...PRIORITY_CODES, ...ALL_COUNTRY_CODES])];

export function getCountryOptions(locale: string): CountryOption[] {
	const displayLocale = locale === 'ja' ? 'ja-JP' : 'en-US';
	let localNames: Intl.DisplayNames | null = null;
	let enNames: Intl.DisplayNames | null = null;

	try {
		localNames = new Intl.DisplayNames([displayLocale], { type: 'region' });
	} catch {
		localNames = null;
	}
	try {
		enNames = new Intl.DisplayNames(['en-US'], { type: 'region' });
	} catch {
		enNames = null;
	}

	const priorityIndex = new Map(PRIORITY_CODES.map((code, i) => [code, i]));

	const options = UNIQUE_CODES.map((code) => {
		const enName = enNames?.of(code) ?? code;
		const name = localNames?.of(code) ?? enName;
		return {
			code,
			name,
			enName,
			label: `${code} · ${name}`,
			searchText: `${code} ${name} ${enName}`.toLowerCase()
		};
	});

	options.sort((a, b) => {
		const pa = priorityIndex.get(a.code);
		const pb = priorityIndex.get(b.code);
		if (pa !== undefined && pb !== undefined) return pa - pb;
		if (pa !== undefined) return -1;
		if (pb !== undefined) return 1;
		return a.name.localeCompare(b.name, displayLocale);
	});

	return options;
}
