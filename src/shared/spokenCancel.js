const CANCELS = /(?:^|[\s,.;:!?…])(?:annule|annules|annulent|cancel)[\s.!?…]*$/iu

export function endsWithCancel(text) {
  return CANCELS.test(String(text ?? ''))
}
