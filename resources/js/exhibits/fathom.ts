declare global {
    interface Window {
        fathom?: { trackEvent(name: string): void }
    }
}

/**
 * Counts an event in Fathom, which app.html loads. Page views count themselves, Inertia's visits
 * included. Nothing is sent off rust.laravel.cloud, or before the script has loaded.
 */
export function track(event: string) {
    window.fathom?.trackEvent(event)
}
