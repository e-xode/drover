export const KNOWN = new Set([
  'key_missing',
  'key_locked',
  'key_exists',
  'bad_passphrase',
  'passphrase_too_short',
  'key_store',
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
  'host_key_changed',
  'auth_failed',
  'tmux_missing',
  'directory_missing',
  'remote_command',
  'terminal_not_found',
  'session_exists',
  'io',
  'ssh'
])

export function normalizeError(error) {
  const code = error && typeof error === 'object' && KNOWN.has(error.code) ? error.code : 'unknown'
  const message = error && typeof error === 'object' && error.message ? String(error.message) : String(error ?? '')
  return { code, message }
}

export function errorKey(error) {
  return `errors.${normalizeError(error).code}`
}
