import * as SecureStore from "expo-secure-store";
import type { KeyValueStore } from "./instances";

/** Keychain (iOS) and Keystore-backed storage (Android), readable only once the phone is unlocked. */
const options: SecureStore.SecureStoreOptions = {
  keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY,
};

export const secureStore: KeyValueStore = {
  get: (key) => SecureStore.getItemAsync(key, options),
  set: (key, value) => SecureStore.setItemAsync(key, value, options),
  remove: (key) => SecureStore.deleteItemAsync(key, options),
};
