import { TouchStick } from '../input/stick'
import { League } from './league'
import { toward } from './sim'

/** How far, in pixels, the mouse is from the car for full speed. */
const MOUSE_REACH = 110

const KEYS: Record<string, [x: number, y: number]> = {
    KeyW: [0, -1], ArrowUp: [0, -1],
    KeyS: [0, 1], ArrowDown: [0, 1],
    KeyA: [-1, 0], ArrowLeft: [-1, 0],
    KeyD: [1, 0], ArrowRight: [1, 0],
}
const BOOST_KEYS = ['Space', 'ShiftLeft', 'ShiftRight']

/**
 * Drives the viewer's car. A thumb anywhere on the element is a joystick, and a second finger
 * boosts. The arrow keys and WASD point the way to go, and Space or Shift boosts. A held mouse
 * button drives toward the pointer, and the right button boosts.
 *
 * Every one of them says which way to go on the screen, and the car steers itself around to it.
 */
export class Controls {
    stick: TouchStick
    /** How far the view is turned from the pitch, in radians. The renderer sets it. */
    viewAngle = 0
    /** Where the viewer's car is on the element, which the mouse steers from. The renderer sets it. */
    anchor = { x: 0, y: 0 }
    /** Whether the page's own boost button is held. */
    isBoostHeld = false

    private held = new Set<string>()
    private mouse: { x: number; y: number } | null = null
    private isRightButtonHeld = false
    private listeners = new AbortController()

    constructor(
        private element: HTMLElement,
        private league: League,
    ) {
        const options = { signal: this.listeners.signal }
        this.stick = new TouchStick(element, this.listeners.signal)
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

    /** Tells the league what the viewer wants. Call it every frame, because the mouse steers from a car that moves. */
    update() {
        const [x, y] = this.way()
        const isBoosting =
            this.isBoostHeld || this.isRightButtonHeld || this.stick.extraFingers > 0 || BOOST_KEYS.some((code) => this.held.has(code))

        // The way to go is on the screen, and the pitch may be turned under it...
        const [cos, sin] = [Math.cos(this.viewAngle), Math.sin(this.viewAngle)]
        this.league.wanted = toward(x * cos + y * sin, y * cos - x * sin, isBoosting)
    }

    /** The way to go on the screen, as a vector no longer than 1. */
    private way(): [x: number, y: number] {
        const thumb = this.stick.value(performance.now())
        if (thumb) return [thumb.x, thumb.y]

        if (this.mouse) {
            const [dx, dy] = [this.mouse.x - this.anchor.x, this.mouse.y - this.anchor.y]
            const distance = Math.hypot(dx, dy)
            if (distance < 14) return [0, 0]
            const pace = Math.min(1, distance / MOUSE_REACH)
            return [(dx / distance) * pace, (dy / distance) * pace]
        }

        let [x, y] = [0, 0]
        for (const code of this.held) if (KEYS[code]) [x, y] = [x + KEYS[code][0], y + KEYS[code][1]]
        const length = Math.hypot(x, y)
        return length > 0 ? [x / length, y / length] : [0, 0]
    }

    private keyDown = (event: KeyboardEvent) => {
        if (event.target instanceof HTMLInputElement || event.metaKey || event.ctrlKey) return
        if (!KEYS[event.code] && !BOOST_KEYS.includes(event.code)) return

        event.preventDefault()
        this.held.add(event.code)
    }

    private keyUp = (event: KeyboardEvent) => {
        this.held.delete(event.code)
    }

    private release = () => {
        this.held.clear()
        this.stick.release()
        this.mouse = null
        this.isRightButtonHeld = false
    }

    private position(event: PointerEvent) {
        const box = this.element.getBoundingClientRect()
        return { x: event.clientX - box.left, y: event.clientY - box.top }
    }

    private pointerDown = (event: PointerEvent) => {
        if (event.pointerType !== 'mouse') return
        event.preventDefault()

        if (event.button === 2) this.isRightButtonHeld = true
        if (event.button !== 0) return
        this.mouse = this.position(event)
        this.element.setPointerCapture(event.pointerId)
    }

    private pointerMove = (event: PointerEvent) => {
        if (event.pointerType === 'mouse' && this.mouse) this.mouse = this.position(event)
    }

    private pointerUp = (event: PointerEvent) => {
        if (event.pointerType !== 'mouse') return
        if (event.button === 2) this.isRightButtonHeld = false
        if (event.button === 0) this.mouse = null
    }
}
