// Passkeys (WebAuthn) in the browser. The server sends ceremony options as JSON with base64url
// binary fields and expects the answer in the same form; these helpers convert both ways so the
// app never handles raw buffers. Nothing secret passes through here: the private key never leaves
// the authenticator.
import type { components } from "./schema";

type Schemas = components["schemas"];
export type PasskeyRegistration = Schemas["PasskeyRegistration"];
export type PasskeyAssertion = Schemas["PasskeyAssertion"];

/** Base64url (no padding) to bytes. */
export function fromBase64url(value: string): Uint8Array<ArrayBuffer> {
  const b64 = value.replace(/-/g, "+").replace(/_/g, "/");
  const bin = atob(b64 + "=".repeat((4 - (b64.length % 4)) % 4));
  const out = new Uint8Array(new ArrayBuffer(bin.length));
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** Bytes to base64url (no padding). */
export function toBase64url(value: ArrayBuffer | ArrayBufferView): string {
  const bytes =
    value instanceof ArrayBuffer
      ? new Uint8Array(value)
      : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Whether this browser can use passkeys at all. */
export function passkeysSupported(): boolean {
  return typeof window !== "undefined" && typeof window.PublicKeyCredential === "function";
}

interface JsonDescriptor {
  id: string;
  type: string;
  transports?: string[];
}

function descriptors(list: unknown): PublicKeyCredentialDescriptor[] | undefined {
  if (!Array.isArray(list)) return undefined;
  return (list as JsonDescriptor[]).map((d) => ({
    id: fromBase64url(d.id),
    type: "public-key",
    ...(d.transports ? { transports: d.transports as AuthenticatorTransport[] } : {}),
  }));
}

/** Registration options from the server, ready for `navigator.credentials.create`. */
export function creationOptions(json: Record<string, unknown>): PublicKeyCredentialCreationOptions {
  const user = json.user as { id: string; name: string; displayName: string };
  return {
    ...(json as unknown as PublicKeyCredentialCreationOptions),
    challenge: fromBase64url(json.challenge as string),
    user: { ...user, id: fromBase64url(user.id) },
    excludeCredentials: descriptors(json.excludeCredentials) ?? [],
  };
}

/** Sign-in options from the server, ready for `navigator.credentials.get`. */
export function requestOptions(json: Record<string, unknown>): PublicKeyCredentialRequestOptions {
  return {
    ...(json as unknown as PublicKeyCredentialRequestOptions),
    challenge: fromBase64url(json.challenge as string),
    allowCredentials: descriptors(json.allowCredentials) ?? [],
  };
}

/** A new credential, in the form the server expects. */
export function registrationJSON(credential: PublicKeyCredential): PasskeyRegistration {
  const r = credential.response as AuthenticatorAttestationResponse;
  return {
    id: credential.id,
    client_data_json: toBase64url(r.clientDataJSON),
    attestation_object: toBase64url(r.attestationObject),
    transports: typeof r.getTransports === "function" ? r.getTransports() : [],
  };
}

/** A sign-in answer, in the form the server expects. */
export function assertionJSON(credential: PublicKeyCredential): PasskeyAssertion {
  const r = credential.response as AuthenticatorAssertionResponse;
  return {
    id: credential.id,
    client_data_json: toBase64url(r.clientDataJSON),
    authenticator_data: toBase64url(r.authenticatorData),
    signature: toBase64url(r.signature),
    user_handle: r.userHandle ? toBase64url(r.userHandle) : null,
  };
}

/** Creates a passkey with the browser from the server's registration options. */
export async function createPasskey(options: Record<string, unknown>): Promise<PasskeyRegistration> {
  const credential = await navigator.credentials.create({ publicKey: creationOptions(options) });
  if (!credential) throw new DOMException("No passkey was created.", "NotAllowedError");
  return registrationJSON(credential as PublicKeyCredential);
}

/** Asks the browser for a passkey answering the server's sign-in options. */
export async function getPasskey(options: Record<string, unknown>): Promise<PasskeyAssertion> {
  const credential = await navigator.credentials.get({ publicKey: requestOptions(options) });
  if (!credential) throw new DOMException("No passkey was chosen.", "NotAllowedError");
  return assertionJSON(credential as PublicKeyCredential);
}
