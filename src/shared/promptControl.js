const SENDING_KINDS = ['claude', 'opencode']

export function offersSend(kind) {
  return SENDING_KINDS.includes(kind)
}
