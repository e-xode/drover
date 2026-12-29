export const MAX_ADDRESS = 2048

const UNSEEN = /[\p{Cc}\p{Cf}\p{Cs}\p{Co}\p{Cn}\p{Z}\p{Default_Ignorable_Code_Point}\u2800]/u
const WEB = /^https?:\/\//i

export function webAddress(text) {
  if (!text || text.length > MAX_ADDRESS || UNSEEN.test(text) || !WEB.test(text) || !URL.canParse(text)) {
    return null
  }
  const url = new URL(text)
  if (url.username || url.password || !url.hostname || url.href.length > MAX_ADDRESS) {
    return null
  }
  return { address: url.href, host: url.host }
}

export function linkTo(uri, shown, alone) {
  const found = webAddress(uri)
  if (!found) {
    return null
  }
  const direct = found.address === shown || found.address === `${shown}/`
  const other = direct ? null : webAddress(alone)?.address
  return { ...found, direct, alone: other === found.address ? null : (other ?? null) }
}
