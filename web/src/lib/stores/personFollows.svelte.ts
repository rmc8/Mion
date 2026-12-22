import { apiRequest, type PersonFollow, type PodcastPerson } from '$lib/api/client.svelte';
import { personKey } from '$lib/utils/persons';

export const personFollowsStore = $state<{ follows: PersonFollow[]; loaded: boolean }>({
	follows: [],
	loaded: false
});

export async function loadPersonFollows(force = false): Promise<PersonFollow[]> {
	if (personFollowsStore.loaded && !force) return personFollowsStore.follows;
	try {
		const follows = await apiRequest<PersonFollow[]>('/api/v1/person-follows');
		personFollowsStore.follows = follows;
		personFollowsStore.loaded = true;
	} catch {
		// keep the previous list when offline or unauthorized
	}
	return personFollowsStore.follows;
}

export function isPersonFollowed(person: { name: string; href?: string | null }): boolean {
	const key = personKey(person.name, person.href);
	return personFollowsStore.follows.some((follow) => follow.key === key);
}

export async function followPerson(person: PodcastPerson): Promise<void> {
	await apiRequest<PersonFollow>('/api/v1/person-follows', {
		method: 'POST',
		body: JSON.stringify({
			name: person.name,
			role: person.role,
			group_name: person.group,
			href: person.href,
			img: person.img
		})
	});
	await loadPersonFollows(true);
}

export async function unfollowPersonById(id: number): Promise<void> {
	await apiRequest(`/api/v1/person-follows/${id}`, { method: 'DELETE' });
	await loadPersonFollows(true);
}

export async function unfollowPersonKey(key: string): Promise<void> {
	const follow = personFollowsStore.follows.find((item) => item.key === key);
	if (!follow) return;
	await unfollowPersonById(follow.id);
}
