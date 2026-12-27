import { createMockBackend } from './mock'
import { createTauriBackend } from './tauri'

export const isNative = Boolean(globalThis.__TAURI_INTERNALS__)

export const backend = isNative ? createTauriBackend() : createMockBackend(globalThis.location?.search || '')
