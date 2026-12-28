try {
  const kept = JSON.parse(localStorage.getItem('drover.theme') || 'null')
  const root = document.documentElement
  for (const [name, value] of Object.entries(kept?.variables || {})) {
    if (/^--color-[a-z-]+$/.test(name) && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(value)) {
      root.style.setProperty(name, value)
    }
  }
  if (kept?.scheme === 'light' || kept?.scheme === 'dark') {
    root.style.colorScheme = kept.scheme
  }
} catch (err) {
  console.error(err)
}
