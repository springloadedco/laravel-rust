import { Camera, Vec3 } from './camera'

/** A press that moves further than this, in CSS pixels, turns or moves the view instead of building. */
const DRAG = 8
/** Holding still this long with sand or water keeps pouring, every POUR_EVERY, in milliseconds. */
const HOLD = 280
const POUR_EVERY = 120
/** How far a key moves the view each frame it's held, in CSS pixels' worth. */
const KEY_PAN = 9

/** A point on the canvas, from -1 to 1 across and up. */
export type At = { x: number; y: number }
export type Press = At & { isErasing: boolean }

type Pointer = {
    x: number
    y: number
    startX: number
    startY: number
    /** What a drag does: turn the view, or move it. */
    drag: 'turn' | 'pan'
    isDragging: boolean
    isErasing: boolean
    isTouch: boolean
    pouring: ReturnType<typeof setTimeout> | null
    hasPoured: boolean
}

/**
 * Mouse, touch and keys on the world.
 *
 * Mouse: a click places, a right click takes away, a drag turns the view, a drag with shift, the
 * middle button or the right button moves it, and the wheel zooms toward the cursor.
 * Touch: a tap places, holding still pours, one finger turns the view, two move and zoom it.
 * Keys: WASD move, arrows and Q/E turn, + and − zoom, R goes back to the start.
 *
 * What a press would do shows before it happens: under the mouse, and under a finger that's down.
 */
export class Controls {
    private pointers = new Map<number, Pointer>()
    private pinch: { apart: number; x: number; y: number } | null = null
    private keys = new Set<string>()

    constructor(
        private canvas: HTMLCanvasElement,
        private camera: Camera,
        private canPour: () => boolean,
        private pointAt: (at: At) => Vec3 | null,
        private onPress: (press: Press) => void,
        private onAim: (at: At | null) => void,
    ) {
        canvas.addEventListener('pointerdown', this.down)
        canvas.addEventListener('pointermove', this.move)
        canvas.addEventListener('pointerup', this.up)
        canvas.addEventListener('pointercancel', this.cancel)
        canvas.addEventListener('pointerleave', this.leave)
        canvas.addEventListener('wheel', this.wheel, { passive: false })
        canvas.addEventListener('contextmenu', this.menu)
        window.addEventListener('keydown', this.keyDown)
        window.addEventListener('keyup', this.keyUp)
        window.addEventListener('blur', this.blur)
    }

    detach() {
        this.stopPouring()
        this.canvas.removeEventListener('pointerdown', this.down)
        this.canvas.removeEventListener('pointermove', this.move)
        this.canvas.removeEventListener('pointerup', this.up)
        this.canvas.removeEventListener('pointercancel', this.cancel)
        this.canvas.removeEventListener('pointerleave', this.leave)
        this.canvas.removeEventListener('wheel', this.wheel)
        this.canvas.removeEventListener('contextmenu', this.menu)
        window.removeEventListener('keydown', this.keyDown)
        window.removeEventListener('keyup', this.keyUp)
        window.removeEventListener('blur', this.blur)
    }

    /** Move and turn the view for the keys held down. Call once a frame. */
    frame() {
        const held = (...keys: string[]) => keys.some((key) => this.keys.has(key))
        const across = (held('d') ? 1 : 0) - (held('a') ? 1 : 0)
        const ahead = (held('w') ? 1 : 0) - (held('s') ? 1 : 0)
        if (across || ahead) this.camera.pan(-across * KEY_PAN, ahead * KEY_PAN, this.canvas.clientHeight)

        const turn = (held('arrowleft', 'q') ? 1 : 0) - (held('arrowright', 'e') ? 1 : 0)
        const tilt = (held('arrowup') ? 1 : 0) - (held('arrowdown') ? 1 : 0)
        if (turn || tilt) this.camera.turn(turn * 0.035, tilt * 0.025)
    }

    private down = (event: PointerEvent) => {
        if (event.button > 2) return

        event.preventDefault()
        this.canvas.setPointerCapture(event.pointerId)
        const isTouch = event.pointerType !== 'mouse'
        const pointer: Pointer = {
            x: event.clientX,
            y: event.clientY,
            startX: event.clientX,
            startY: event.clientY,
            drag: event.button !== 0 || event.shiftKey ? 'pan' : 'turn',
            isDragging: false,
            isErasing: event.button === 2,
            isTouch,
            pouring: null,
            hasPoured: false,
        }
        this.pointers.set(event.pointerId, pointer)

        if (this.pointers.size > 1) {
            // A second finger moves and zooms the view: the first one no longer places anything...
            this.stopPouring()
            this.pointers.forEach((each) => (each.isDragging = true))
            this.pinch = this.spread()
            this.onAim(null)
            return
        }

        this.onAim(this.local(event))
        if (this.canPour() && !pointer.isErasing && event.button === 0) {
            const pour = () => {
                this.onPress({ ...this.local(pointer), isErasing: false })
                pointer.hasPoured = true
                pointer.pouring = setTimeout(pour, POUR_EVERY)
            }
            pointer.pouring = setTimeout(pour, HOLD)
        }
    }

    private move = (event: PointerEvent) => {
        const pointer = this.pointers.get(event.pointerId)
        if (!pointer) {
            if (event.pointerType === 'mouse') this.onAim(this.local(event))
            return
        }

        const [dx, dy] = [event.clientX - pointer.x, event.clientY - pointer.y]
        pointer.x = event.clientX
        pointer.y = event.clientY

        if (this.pointers.size >= 2) {
            const now = this.spread()
            if (this.pinch && now) {
                const middle = this.local({ clientX: now.x, clientY: now.y })
                this.camera.zoom(this.pinch.apart / now.apart, this.pointAt(middle))
                this.camera.pan(now.x - this.pinch.x, now.y - this.pinch.y, this.canvas.clientHeight)
            }
            this.pinch = now
            return
        }

        if (!pointer.isDragging && Math.hypot(pointer.x - pointer.startX, pointer.y - pointer.startY) > DRAG) {
            pointer.isDragging = true
            this.stopPouring()
            this.onAim(null)
        }
        if (pointer.isDragging) {
            if (pointer.drag === 'pan') this.camera.pan(dx, dy, this.canvas.clientHeight)
            else this.camera.turn(-dx * 0.008, dy * 0.006)
        } else {
            this.onAim(this.local(event))
        }
    }

    private up = (event: PointerEvent) => {
        const pointer = this.pointers.get(event.pointerId)
        if (!pointer) return

        const wasAlone = this.pointers.size === 1
        this.cancel(event)
        if (wasAlone && !pointer.isDragging && !pointer.hasPoured) this.onPress({ ...this.local(event), isErasing: pointer.isErasing })
        this.onAim(pointer.isTouch ? null : this.local(event))
    }

    private cancel = (event: PointerEvent) => {
        const pointer = this.pointers.get(event.pointerId)
        if (pointer?.pouring) clearTimeout(pointer.pouring)
        this.pointers.delete(event.pointerId)
        this.pinch = this.pointers.size >= 2 ? this.spread() : null
        if (event.type === 'pointercancel') this.onAim(null)
    }

    private leave = (event: PointerEvent) => {
        if (event.pointerType === 'mouse' && !this.pointers.has(event.pointerId)) this.onAim(null)
    }

    private wheel = (event: WheelEvent) => {
        event.preventDefault()
        const at = this.local(event)
        this.camera.zoom(Math.exp(event.deltaY * 0.0015), this.pointAt(at))
        this.onAim(at)
    }

    private menu = (event: Event) => event.preventDefault()

    private keyDown = (event: KeyboardEvent) => {
        if (event.metaKey || event.ctrlKey || event.altKey) return
        if (event.target instanceof HTMLElement && event.target.closest('input, textarea, dialog[open]')) return

        const key = event.key.toLowerCase()
        if (['w', 'a', 's', 'd', 'q', 'e', 'arrowleft', 'arrowright', 'arrowup', 'arrowdown'].includes(key)) {
            event.preventDefault()
            this.keys.add(key)
        } else if (key === '+' || key === '=') {
            this.camera.zoom(0.85)
        } else if (key === '-' || key === '_') {
            this.camera.zoom(1 / 0.85)
        } else if (key === 'r') {
            this.camera.reset()
        }
    }

    private keyUp = (event: KeyboardEvent) => this.keys.delete(event.key.toLowerCase())

    private blur = () => this.keys.clear()

    private stopPouring() {
        this.pointers.forEach((pointer) => {
            if (pointer.pouring) clearTimeout(pointer.pouring)
            pointer.pouring = null
        })
    }

    /** How far apart the first two fingers are, and the point between them. */
    private spread() {
        const [a, b] = [...this.pointers.values()]
        if (!a || !b) return null

        return { apart: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)), x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }
    }

    private local(at: { clientX: number; clientY: number } | { x: number; y: number }): At {
        const box = this.canvas.getBoundingClientRect()
        const [x, y] = 'clientX' in at ? [at.clientX, at.clientY] : [at.x, at.y]

        return { x: ((x - box.left) / box.width) * 2 - 1, y: 1 - ((y - box.top) / box.height) * 2 }
    }
}
