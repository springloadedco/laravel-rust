/** How often a palette looks at its variables again, in milliseconds, so a change of appearance reaches the canvas. */
const REFRESH = 500

/**
 * The colours a canvas paints with, read from CSS variables on its element: `floor` is `--c-floor`.
 * The page's stylesheet sets them from the brand's palette for light and for dark, so the canvas
 * follows the page. Call `at(now)` once a frame.
 */
export class Palette<Name extends string> {
    private colors = {} as Record<Name, string>
    private readAt = -Infinity

    constructor(
        private element: Element,
        private names: readonly Name[],
    ) {}

    at(now: number): Record<Name, string> {
        if (now - this.readAt >= REFRESH) {
            const style = getComputedStyle(this.element)
            for (const name of this.names) this.colors[name] = style.getPropertyValue(`--c-${name}`).trim() || '#000'
            this.readAt = now
        }

        return this.colors
    }
}
