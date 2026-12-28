export function warnsOfWindows(presented, warned) {
  return Boolean(presented.windows) && !presented.windowsEngine && !warned
}
