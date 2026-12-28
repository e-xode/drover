export function warnsOfWindows(presented, warned) {
  return Boolean(presented.windows) && !presented.windowsEngine && !warned
}

export function kindLabelKey(kind, windows) {
  return kind === 'bash' && windows ? 'kinds.powershell' : `kinds.${kind}`
}
