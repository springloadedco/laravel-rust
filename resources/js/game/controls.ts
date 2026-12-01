import { TouchStick } from '../input/stick'
import { Game } from './game'

/** How far, in pixels, the mouse is from the player for full speed. */
const MOUSE_REACH = 90

const KEYS: Record<string, [x: number, y: number]> = {
    KeyW: [0, -1], ArrowUp: [0, -1],
    KeyS: [0, 1], ArrowDown: [0, 1],
    KeyA: [-1, 0], ArrowLeft: [-1, 0],
    KeyD: [1, 0], ArrowRight: [1, 0],
}

/**
 * Steers the viewer's player. A thumb anywhere on the element is a joystick, and a second finger
 * dashes. A held mouse button steers toward the pointer, and the right button dashes. The arrow
 * keys and WASD steer, and Space dashes.
 */
export class Controls {
    stick: TouchStick
    /** Where the viewer's player is on the element, which the mouse steers from. The renderer sets it. */
    anchor = { x: 0, y: 0 }

    private held = new Set<string>()
    private mouse: { x: number; y: number } | null = null
    private listeners = new AbortController()

    constructor(
        private element: HTMLElement,
        private game: Game,
    ) {
        const options = { signal: this.listeners.signal }
        this.stick = new TouchStick(element, this.listeners.signal)
        this.stick.onExtraFinger = () => game.startDash()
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
        const thumb = this.stick.value(performance.now())
        if (thumb) return this.game.setSteer(thumb.x, thumb.y)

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
        this.stick.release()
        this.mouse = null
    }

    private position(event: PointerEvent) {
        const box = this.element.getBoundingClientRect()
        return { x: event.clientX - box.left, y: event.clientY - box.top }
    }

    private pointerDown = (event: PointerEvent) => {
        if (event.pointerType !== 'mouse') return
        event.preventDefault()

        if (event.button === 2) return this.game.startDash()
        if (event.button !== 0) return
        this.mouse = this.position(event)
        this.element.setPointerCapture(event.pointerId)
    }

    private pointerMove = (event: PointerEvent) => {
        if (event.pointerType === 'mouse' && this.mouse) this.mouse = this.position(event)
    }

    private pointerUp = (event: PointerEvent) => {
        if (event.pointerType === 'mouse' && event.button === 0) this.mouse = null
    }
}
