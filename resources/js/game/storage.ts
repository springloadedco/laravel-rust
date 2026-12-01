// Browser storage that still works, without remembering, where storage is blocked.

export function stored(key: string): string | null {
    try {
        return localStorage.getItem(key)
    } catch {
        return null
    }
}

export function store(key: string, value: string) {
    try {
        localStorage.setItem(key, value)
    } catch {
        // Private windows may refuse, and the game works without it.
    }
}

/** The key that says whose points this browser plays for. */
export function playerKey(): string {
    const existing = stored('crab-tag-key')
    if (existing) return existing

    const bytes = crypto.getRandomValues(new Uint8Array(16))
    const key = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')
    store('crab-tag-key', key)
    return key
}
