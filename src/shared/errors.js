export const KNOWN = new Set([
  'key_missing',
  'key_locked',
  'key_exists',
  'bad_passphrase',
  'passphrase_too_short',
  'key_store',
  'keys_erased',
  'key_needs_code',
  'key_file_unreadable',
  'key_file_unsupported',
  'key_file_locked',
  'key_too_large',
  'config_invalid',
  'key_unknown',
  'image_unsupported',
  'image_too_large',
  'host_key_unknown',
  'invalid_name',
  'invalid_input',
  'machine_not_found',
  'unreachable',
  'timeout',
  'machine_busy',
  'link_lost',
  'host_key_changed',
  'auth_failed',
  'password_needed',
  'password_refused',
  'password_unavailable',
  'password_second_step',
  'password_expired',
  'password_store',
  'tmux_missing',
  'windows_machine',
  'directory_missing',
  'remote_command',
  'terminal_not_found',
  'session_exists',
  'engine_not_bundled',
  'engine_unsupported',
  'engine_install_failed',
  'engine_version',
  'engine_unreachable',
  'engine_unusable',
  'engine_unsafe',
  'engine_required',
  'engine_lost',
  'engine_confined',
  'engine_not_lowered',
  'engine_list_unsaved',
  'dictation_unavailable',
  'dictation_failed',
  'dictation_nothing',
  'dictation_denied',
  'voice_address',
  'voice_key_missing',
  'voice_key_refused',
  'voice_paused',
  'voice_unreachable',
  'voice_failed',
  'voice_too_long',
  'microphone_unavailable',
  'speech_long',
  'reply_engine',
  'reply_tmux',
  'reply_restart',
  'io',
  'ssh'
])

const STOPPING = new Set([
  'auth_failed',
  'password_needed',
  'password_refused',
  'password_unavailable',
  'password_second_step',
  'password_expired',
  'host_key_changed',
  'host_key_unknown',
  'key_unknown',
  'windows_machine',
  'tmux_missing',
  'engine_unusable',
  'engine_unsafe',
  'engine_version'
])

export function stopsRetrying(error) {
  return Boolean(error) && STOPPING.has(normalizeError(error).code)
}

export function stopsTab(error, tab) {
  const aboutTheEngineOnly = !tab.engine && normalizeError(error).code.startsWith('engine_')
  return stopsRetrying(error) && !aboutTheEngineOnly
}

export function normalizeError(error) {
  const code = error && typeof error === 'object' && KNOWN.has(error.code) ? error.code : 'unknown'
  const message = error && typeof error === 'object' && error.message ? String(error.message) : String(error ?? '')
  return { code, message }
}

export function errorKey(error) {
  return `errors.${normalizeError(error).code}`
}
