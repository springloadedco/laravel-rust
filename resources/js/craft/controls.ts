import { Camera } from './camera'

/** A press that moves further than this, in CSS pixels, turns the world instead of building. */
const DRAG = 8
/** Holding still this long with sand or water keeps pouring, every POUR_EVERY, in milliseconds. */
const HOLD = 280
const POUR_EVERY = 110

export type Press = { x: number; y: number; isErasing: boolean }

type Pointer = { startX: number; startY: number; x: number; y: number; isDrag: boolean; isErasing: boolean; pouring: ReturnType<typeof setTimeout> | null; hasPoured: boolean }

/**
 * Mouse, touch and keys on the world. A tap or click builds, a right click or the Erase tool takes
 * away, a drag turns the world, and a pinch, the wheel or + and − zoom. Holding still pours.
 */
export class Controls {
    private pointers = new Map<number, Pointer>()
    private pinch: number | null = null

    constructor(
        private canvas: HTMLCanvasElement,
        private camera: Camera,
        private canPour: () => boolean,
        private onPress: (press: Press) => void,
        private onHover: (at: { x: number; y: number } | null) => void,
    ) {
        canvas.addEventListener('pointerdown', this.down)
        canvas.addEventListener('pointermove', this.move)
        canvas.addEventListener('pointerup', this.up)
        canvas.addEventListener('pointercancel', this.cancel)
        canvas.addEventListener('pointerleave', this.leave)
        canvas.addEventListener('wheel', this.wheel, { passive: false })
        canvas.addEventListener('contextmenu', this.menu)
        window.addEventListener('keydown', this.key)
    }

    detach() {
        this.pointers.forEach((pointer) => pointer.pouring && clearTimeout(pointer.pouring))
        this.canvas.removeEventListener('pointerdown', this.down)
        this.canvas.removeEventListener('pointermove', this.move)
        this.canvas.removeEventListener('pointerup', this.up)
        this.canvas.removeEventListener('pointercancel', this.cancel)
        this.canvas.removeEventListener('pointerleave', this.leave)
        this.canvas.removeEventListener('wheel', this.wheel)
        this.canvas.removeEventListener('contextmenu', this.menu)
        window.removeEventListener('keydown', this.key)
    }

    private down = (event: PointerEvent) => {
        if (event.button !== 0 && event.button !== 2) return

        event.preventDefault()
        this.canvas.setPointerCapture(event.pointerId)
        const pointer: Pointer = { startX: event.clientX, startY: event.clientY, x: event.clientX, y: event.clientY, isDrag: false, isErasing: event.button === 2, pouring: null, hasPoured: false }
        this.pointers.set(event.pointerId, pointer)
        this.onHover(event.pointerType === 'mouse' ? this.local(event) : null)

        if (this.pointers.size === 1 && this.canPour() && !pointer.isErasing) {
            const pour = () => {
                this.onPress({ ...this.local(pointer), isErasing: false })
                pointer.hasPoured = true
                pointer.pouring = setTimeout(pour, POUR_EVERY)
            }
            pointer.pouring = setTimeout(pour, HOLD)
        } else {
            this.stopPouring()
        }
    }

    private move = (event: PointerEvent) => {
        const pointer = this.pointers.get(event.pointerId)
        if (!pointer) {
            if (event.pointerType === 'mouse') this.onHover(this.local(event))
            return
        }

        const [dx, dy] = [event.clientX - pointer.x, event.clientY - pointer.y]
        pointer.x = event.clientX
        pointer.y = event.clientY

        if (this.pointers.size === 2) {
            const [a, b] = [...this.pointers.values()]
            const apart = Math.hypot(a.x - b.x, a.y - b.y)
            if (this.pinch) this.camera.zoom(this.pinch / apart)
            this.pinch = apart
            a.isDrag = b.isDrag = true
            return
        }

        if (!pointer.isDrag && Math.hypot(pointer.x - pointer.startX, pointer.y - pointer.startY) > DRAG) {
            pointer.isDrag = true
            this.stopPouring()
        }
        if (pointer.isDrag) {
            this.camera.turn(-dx * 0.008, dy * 0.006)
            this.onHover(null)
        } else if (event.pointerType === 'mouse') {
            this.onHover(this.local(event))
        }
    }

    private up = (event: PointerEvent) => {
        const pointer = this.pointers.get(event.pointerId)
        if (!pointer) return

        this.cancel(event)
        if (!pointer.isDrag && !pointer.hasPoured) this.onPress({ ...this.local(event), isErasing: pointer.isErasing })
        if (event.pointerType === 'mouse') this.onHover(this.local(event))
    }

    private cancel = (event: PointerEvent) => {
        const pointer = this.pointers.get(event.pointerId)
        if (pointer?.pouring) clearTimeout(pointer.pouring)
        this.pointers.delete(event.pointerId)
        if (this.pointers.size < 2) this.pinch = null
    }

    private leave = (event: PointerEvent) => {
        if (event.pointerType === 'mouse' && !this.pointers.has(event.pointerId)) this.onHover(null)
    }

    private wheel = (event: WheelEvent) => {
        event.preventDefault()
        this.camera.zoom(Math.exp(event.deltaY * 0.0015))
    }

    private menu = (event: Event) => event.preventDefault()

    private key = (event: KeyboardEvent) => {
        if (event.target instanceof HTMLElement && event.target.closest('input, textarea, dialog[open]')) return

        const turns: Record<string, [number, number]> = { ArrowLeft: [0.08, 0], ArrowRight: [-0.08, 0], ArrowUp: [0, 0.06], ArrowDown: [0, -0.06] }
        if (turns[event.key]) {
            event.preventDefault()
            this.camera.turn(...turns[event.key])
        } else if (event.key === '+' || event.key === '=') {
            this.camera.zoom(0.9)
        } else if (event.key === '-' || event.key === '_') {
            this.camera.zoom(1 / 0.9)
        }
    }

    private stopPouring() {
        this.pointers.forEach((pointer) => {
            if (pointer.pouring) clearTimeout(pointer.pouring)
            pointer.pouring = null
        })
    }

    /** A point on the canvas, from -1 to 1 across and up. */
    private local(at: { clientX: number; clientY: number } | { x: number; y: number }) {
        const box = this.canvas.getBoundingClientRect()
        const [x, y] = 'clientX' in at ? [at.clientX, at.clientY] : [at.x, at.y]

        return { x: ((x - box.left) / box.width) * 2 - 1, y: 1 - ((y - box.top) / box.height) * 2 }
    }
}
