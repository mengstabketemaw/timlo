// Updates from GitHub Releases. The phone checks on launch and every few
// hours; installing downloads the release APK and opens Android's installer.
// The desktop builds from source, so it only shows its version.

import { api, errText } from './api'

const REPO = 'mengstabketemaw/timlo'
const EVERY_MS = 6 * 3600_000

export const isAndroid = /android/i.test(navigator.userAgent)

export const update = $state({
  current: '',
  latest: '',
  /** APK download URL of the latest release, when newer than this build. */
  url: '',
  notes: '',
  checkedAt: 0,
  checking: false,
  /** idle | downloading | permission | installing | failed */
  phase: 'idle',
  percent: 0,
  error: '',
  dismissed: '',
})

/** -1, 0 or 1 comparing "1.2.3"-style versions. */
function cmp(a: string, b: string): number {
  const pa = a.split('.').map((n) => parseInt(n, 10) || 0)
  const pb = b.split('.').map((n) => parseInt(n, 10) || 0)
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0)
    if (d) return Math.sign(d)
  }
  return 0
}

export async function checkForUpdate(force = false) {
  if (update.checking || (!force && Date.now() - update.checkedAt < EVERY_MS)) return
  update.checking = true
  update.error = ''
  try {
    if (!update.current) update.current = await api.appVersion()
    const r = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers: { Accept: 'application/vnd.github+json' },
    })
    if (r.status === 404) {
      update.latest = ''
      update.url = ''
    } else if (!r.ok) {
      throw new Error(`GitHub said ${r.status}`)
    } else {
      const rel = await r.json()
      const latest = String(rel.tag_name ?? '').replace(/^v/, '')
      const apk = (rel.assets ?? []).find((a: { name: string }) => a.name.endsWith('.apk'))
      update.latest = latest
      update.notes = rel.body ?? ''
      update.url = latest && apk && cmp(latest, update.current) > 0 ? apk.browser_download_url : ''
    }
    update.checkedAt = Date.now()
  } catch (e) {
    update.error = `Couldn't check for updates: ${errText(e)}`
  } finally {
    update.checking = false
  }
}

let poll: ReturnType<typeof setInterval> | undefined

export async function installUpdate() {
  if (!update.url) return
  update.error = ''
  try {
    await api.installUpdate(update.url)
  } catch (e) {
    update.error = errText(e)
    return
  }
  clearInterval(poll)
  poll = setInterval(async () => {
    try {
      const s = await api.updateState()
      update.phase = s.phase
      update.percent = s.percent
      if (s.phase === 'failed') update.error = `Update failed: ${s.error}`
      if (s.phase !== 'downloading') clearInterval(poll)
    } catch {
      clearInterval(poll)
    }
  }, 400)
}
