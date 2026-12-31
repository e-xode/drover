const CANCELS = /(?:^|[\s,.;:!?…])(?:annule|annules|annulent|cancel)[\s.!?…]*$/iu
const TAKES_BACK = /(?:^\s*|(?:^|[\s,.;:!?…])(?:non|finalement)[\s,.;:!?…]+)(?:annuler|annulé)[\s.!?…]*$/iu

export function endsWithCancel(text) {
  const said = String(text ?? '')
  return CANCELS.test(said) || TAKES_BACK.test(said)
}
