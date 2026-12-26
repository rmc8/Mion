export type PasskeyErrorCode = 'PASSKEY_CANCELLED' | 'PASSKEY_UNSUPPORTED';

export class PasskeyError extends Error {
	readonly code: PasskeyErrorCode;

	constructor(code: PasskeyErrorCode) {
		super(code);
		this.name = 'PasskeyError';
		this.code = code;
	}
}

export function isPasskeySupported(): boolean {
	return (
		typeof window !== 'undefined' &&
		typeof window.PublicKeyCredential !== 'undefined' &&
		typeof navigator !== 'undefined' &&
		typeof navigator.credentials !== 'undefined' &&
		window.isSecureContext
	);
}

export function base64UrlToBytes(input: string): Uint8Array<ArrayBuffer> {
	const padded = input.replace(/-/g, '+').replace(/_/g, '/');
	const padLen = (4 - (padded.length % 4)) % 4;
	const binary = atob(padded + '='.repeat(padLen));
	const buffer = new ArrayBuffer(binary.length);
	const bytes = new Uint8Array(buffer);
	for (let i = 0; i < binary.length; i += 1) {
		bytes[i] = binary.charCodeAt(i);
	}
	return bytes;
}

export function bytesToBase64Url(buffer: ArrayBuffer | Uint8Array): string {
	const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
	let binary = '';
	for (let i = 0; i < bytes.length; i += 1) {
		binary += String.fromCharCode(bytes[i]);
	}
	return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '');
}

export interface PasskeyRegisterPayload {
	credential_id: string;
	public_key: string;
	client_data_json: string;
	transports?: string[];
}

export interface PasskeyLoginPayload {
	credential_id: string;
	authenticator_data: string;
	client_data_json: string;
	signature: string;
}

export async function createPasskeyCredential(
	publicKeyOptions: Record<string, unknown>
): Promise<PasskeyRegisterPayload> {
	const user = publicKeyOptions.user as Record<string, unknown>;
	const excludeRaw = (publicKeyOptions.excludeCredentials as Array<{ id: string; type: PublicKeyCredentialType }> | undefined) ?? [];
	const creationOptions: PublicKeyCredentialCreationOptions = {
		...(publicKeyOptions as unknown as PublicKeyCredentialCreationOptions),
		challenge: base64UrlToBytes(String(publicKeyOptions.challenge)),
		user: {
			...(user as unknown as PublicKeyCredentialUserEntity),
			id: base64UrlToBytes(String(user.id))
		},
		excludeCredentials: excludeRaw.map((cred) => ({
			...cred,
			id: base64UrlToBytes(cred.id)
		}))
	};

	const credential = (await navigator.credentials.create({
		publicKey: creationOptions
	})) as PublicKeyCredential | null;
	if (!credential) {
		throw new PasskeyError('PASSKEY_CANCELLED');
	}
	const response = credential.response as AuthenticatorAttestationResponse;
	const spki = response.getPublicKey?.();
	if (!spki) {
		throw new PasskeyError('PASSKEY_UNSUPPORTED');
	}
	return {
		credential_id: bytesToBase64Url(credential.rawId),
		public_key: bytesToBase64Url(spki),
		client_data_json: bytesToBase64Url(response.clientDataJSON),
		transports: response.getTransports?.()
	};
}

export async function getPasskeyAssertion(
	publicKeyOptions: Record<string, unknown>
): Promise<PasskeyLoginPayload> {
	const allowRaw = (publicKeyOptions.allowCredentials as Array<{ id: string; type: PublicKeyCredentialType }> | undefined) ?? [];
	const requestOptions: PublicKeyCredentialRequestOptions = {
		...(publicKeyOptions as unknown as PublicKeyCredentialRequestOptions),
		challenge: base64UrlToBytes(String(publicKeyOptions.challenge)),
		allowCredentials: allowRaw.length
			? allowRaw.map((cred) => ({
					...cred,
					id: base64UrlToBytes(cred.id)
				}))
			: undefined
	};

	const credential = (await navigator.credentials.get({
		publicKey: requestOptions
	})) as PublicKeyCredential | null;
	if (!credential) {
		throw new PasskeyError('PASSKEY_CANCELLED');
	}
	const response = credential.response as AuthenticatorAssertionResponse;
	return {
		credential_id: bytesToBase64Url(credential.rawId),
		authenticator_data: bytesToBase64Url(response.authenticatorData),
		client_data_json: bytesToBase64Url(response.clientDataJSON),
		signature: bytesToBase64Url(response.signature)
	};
}
