import { Tool } from './brush'

/** How long a mark lasts, in milliseconds: about as long as the stroke takes to come back from the server. */
const LASTS = 300

type Mark = { path: number[]; radius: number; color: string; at: number }

/**
 * Shows each stroke under the finger at once, on a canvas laid over the world, and fades it as the
 * real one arrives. The world itself changes only when the server says so.
 */
export class Ghost {
    private marks: Mark[] = []
    private context: CanvasRenderingContext2D

    constructor(
        private canvas: HTMLCanvasElement,
        size: { width: number; height: number },
    ) {
        canvas.width = size.width
        canvas.height = size.height
        this.context = canvas.getContext('2d')!
        this.context.lineCap = 'round'
        this.context.lineJoin = 'round'
    }

    /** A dot at one cell, or a line through several, as x then y for each. */
    add(path: number[], tool: Tool) {
        this.marks.push({ path, radius: tool.radius, color: tool.color, at: performance.now() })
    }

    draw(now: number) {
        const context = this.context
        context.clearRect(0, 0, this.canvas.width, this.canvas.height)
        this.marks = this.marks.filter((mark) => now - mark.at < LASTS)

        for (const { path, radius, color, at } of this.marks) {
            context.globalAlpha = 1 - (now - at) / LASTS
            context.fillStyle = context.strokeStyle = color
            context.lineWidth = radius * 2 + 1
            context.beginPath()

            if (path.length === 2) {
                context.arc(path[0] + 0.5, path[1] + 0.5, radius + 0.5, 0, Math.PI * 2)
                context.fill()
                continue
            }

            context.moveTo(path[0] + 0.5, path[1] + 0.5)
            for (let point = 2; point < path.length; point += 2) context.lineTo(path[point] + 0.5, path[point + 1] + 0.5)
            context.stroke()
        }
    }
}
