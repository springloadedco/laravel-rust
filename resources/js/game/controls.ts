import { Game } from './game'

/** How far, in pixels, a thumb travels from where it landed for full speed. */
export const STICK_RADIUS = 52
/** The share of that travel that counts as standing still. */
const DEAD_ZONE = 0.14
/** How far, in pixels, the mouse is from the player for full speed. */
const MOUSE_REACH = 90

const KEYS: Record<string, [x: number, y: number]> = {
    KeyW: [0, -1], ArrowUp: [0, -1],
    KeyS: [0, 1], ArrowDown: [0, 1],
    KeyA: [-1, 0], ArrowLeft: [-1, 0],
    KeyD: [1, 0], ArrowRight: [1, 0],
}

/** A touch joystick: where the thumb landed, and where it is from there, as a vector no longer than 1. */
export type Stick = { originX: number; originY: number; x: number; y: number }

/**
 * Steers the viewer's player. A thumb anywhere on the element is a joystick, and a second finger
 * dashes. A held mouse button steers toward the pointer, and the right button dashes. The arrow
 * keys and WASD steer, and Space dashes.
 */
export class Controls {
    stick: Stick | null = null
    /** Where the viewer's player is on the element, which the mouse steers from. The renderer sets it. */
    anchor = { x: 0, y: 0 }

    private held = new Set<string>()
    private stickPointer: number | null = null
    private mouse: { x: number; y: number } | null = null
    private listeners = new AbortController()

    constructor(
        private element: HTMLElement,
        private game: Game,
    ) {
        const options = { signal: this.listeners.signal }
        window.addEventListener('keydown', this.keyDown, options)
        window.addEventListener('keyup', this.keyUp, options)
        window.addEventListener('blur', this.release, options)
        element.addEventListener('pointerdown', this.pointerDown, options)
        element.addEventListener('pointermove', this.pointerMove, options)
        element.addEventListener('pointerup', this.pointerUp, options)
        element.addEventListener('pointercancel', this.pointerUp, options)
        element.addEventListener('contextmenu', (event) => event.preventDefault(), options)
    }

    detach() {
        this.listeners.abort()
    }

    /** Sends the game the way to go. Call it every frame, because the mouse steers from a player that moves. */
    update() {
        if (this.stick) return this.game.setSteer(this.stick.x, this.stick.y)

        if (this.mouse) {
            const [dx, dy] = [this.mouse.x - this.anchor.x, this.mouse.y - this.anchor.y]
            const distance = Math.hypot(dx, dy)
            if (distance < 12) return this.game.setSteer(0, 0)
            const pace = Math.min(1, distance / MOUSE_REACH)
            return this.game.setSteer((dx / distance) * pace, (dy / distance) * pace)
        }

        let [x, y] = [0, 0]
        for (const code of this.held) [x, y] = [x + KEYS[code][0], y + KEYS[code][1]]
        this.game.setSteer(x, y)
    }

    private keyDown = (event: KeyboardEvent) => {
        if (event.target instanceof HTMLInputElement || event.metaKey || event.ctrlKey) return

        if (event.code === 'Space') {
            event.preventDefault()
            if (!event.repeat) this.game.startDash()
        } else if (KEYS[event.code]) {
            event.preventDefault()
            this.held.add(event.code)
        }
    }

    private keyUp = (event: KeyboardEvent) => {
        this.held.delete(event.code)
    }

    private release = () => {
        this.held.clear()
        this.stick = null
        this.stickPointer = null
        this.mouse = null
    }

    private position(event: PointerEvent) {
        const box = this.element.getBoundingClientRect()
        return { x: event.clientX - box.left, y: event.clientY - box.top }
    }

    private pointerDown = (event: PointerEvent) => {
        event.preventDefault()
        const { x, y } = this.position(event)

        if (event.pointerType === 'mouse') {
            if (event.button === 2) return this.game.startDash()
            if (event.button !== 0) return
            this.mouse = { x, y }
            this.element.setPointerCapture(event.pointerId)
            return
        }

        // The browser keeps sending a finger's moves to the element it landed on, so there is nothing to capture...
        if (this.stickPointer !== null) return this.game.startDash()
        this.stickPointer = event.pointerId
        this.stick = { originX: x, originY: y, x: 0, y: 0 }
    }

    private pointerMove = (event: PointerEvent) => {
        const { x, y } = this.position(event)

        if (event.pointerType === 'mouse') {
            if (this.mouse) this.mouse = { x, y }
            return
        }
        if (event.pointerId !== this.stickPointer || !this.stick) return

        let [dx, dy] = [x - this.stick.originX, y - this.stick.originY]
        const distance = Math.hypot(dx, dy)
        // A thumb that travels past the edge drags the joystick along with it...
        if (distance > STICK_RADIUS) {
            this.stick.originX += (dx / distance) * (distance - STICK_RADIUS)
            this.stick.originY += (dy / distance) * (distance - STICK_RADIUS)
            ;[dx, dy] = [(dx / distance) * STICK_RADIUS, (dy / distance) * STICK_RADIUS]
        }

        const travel = Math.min(distance, STICK_RADIUS) / STICK_RADIUS
        const pace = travel < DEAD_ZONE ? 0 : (travel - DEAD_ZONE) / (1 - DEAD_ZONE)
        this.stick.x = distance > 0 ? (dx / Math.min(distance, STICK_RADIUS)) * pace : 0
        this.stick.y = distance > 0 ? (dy / Math.min(distance, STICK_RADIUS)) * pace : 0
    }

    private pointerUp = (event: PointerEvent) => {
        if (event.pointerType === 'mouse') {
            if (event.button === 0) this.mouse = null
            return
        }
        if (event.pointerId !== this.stickPointer) return
        this.stick = null
        this.stickPointer = null
    }
}
