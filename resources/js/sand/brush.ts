/** How often what a finger painted is sent, in milliseconds. A finger held still keeps pouring. */
const SEND_EVERY = 50
/** A path is sent early once it passes through this many cells. The server takes 64. */
const MAX_POINTS = 48

export type Tool = { element: number; radius: number; color: string }

/** Turns fingers and the mouse on the canvas into paths of cells, and sends them to the server. */
export class Brush {
    /** For each pointer that is down, the cells it has passed through since the last send, as x then y. */
    private paths = new Map<number, number[]>()
    private timer: ReturnType<typeof setInterval>

    /** `onMark` hears about each dot and line as the pointer makes it, before the server does. */
    constructor(
        private canvas: HTMLCanvasElement,
        private size: { width: number; height: number },
        private tool: () => Tool,
        private onMark: (path: number[], tool: Tool) => void,
    ) {
        canvas.addEventListener('pointerdown', this.down)
        canvas.addEventListener('pointermove', this.move)
        canvas.addEventListener('pointerup', this.up)
        canvas.addEventListener('pointercancel', this.up)
        this.timer = setInterval(() => this.paths.forEach((_, pointer) => this.send(pointer)), SEND_EVERY)
    }

    detach() {
        clearInterval(this.timer)
        this.canvas.removeEventListener('pointerdown', this.down)
        this.canvas.removeEventListener('pointermove', this.move)
        this.canvas.removeEventListener('pointerup', this.up)
        this.canvas.removeEventListener('pointercancel', this.up)
    }

    private cell(event: PointerEvent): [number, number] {
        const box = this.canvas.getBoundingClientRect()
        const along = (at: number, length: number, cells: number) =>
            Math.max(0, Math.min(cells - 1, Math.floor((at / length) * cells)))

        return [
            along(event.clientX - box.left, box.width, this.size.width),
            along(event.clientY - box.top, box.height, this.size.height),
        ]
    }

    private down = (event: PointerEvent) => {
        if (event.button !== 0) return

        event.preventDefault()
        this.canvas.setPointerCapture(event.pointerId)
        this.paths.set(event.pointerId, this.cell(event))
        this.send(event.pointerId)
    }

    private move = (event: PointerEvent) => {
        const path = this.paths.get(event.pointerId)
        if (!path) return

        const [x, y] = this.cell(event)
        const [fromX, fromY] = path.slice(-2)
        if (fromX === x && fromY === y) return

        path.push(x, y)
        this.onMark([fromX, fromY, x, y], this.tool())
        if (path.length >= MAX_POINTS * 2) this.send(event.pointerId)
    }

    private up = (event: PointerEvent) => {
        if (!this.paths.has(event.pointerId)) return

        this.send(event.pointerId)
        this.paths.delete(event.pointerId)
    }

    /** Send a pointer's path, and start its next one where this one ended. */
    private send(pointer: number) {
        const path = this.paths.get(pointer)
        if (!path) return

        const { element, radius } = this.tool()
        this.paths.set(pointer, path.slice(-2))
        // A pointer that hasn't moved is still pouring where it is...
        if (path.length === 2) this.onMark(path, this.tool())

        // A stroke that doesn't arrive is one fewer on everyone's canvas, this one included...
        fetch('/api/sand/strokes', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
            body: JSON.stringify({ element, radius, path }),
        }).catch(() => {})
    }
}
