/** How far, in pixels, a thumb travels from the middle of the joystick for full speed. */
export const STICK_RADIUS = 56
/** The share of that travel that counts as standing still. */
const DEAD_ZONE = 0.12
/** The joystick's ring stays this far, in pixels, inside the screen's edges. */
const EDGE_MARGIN = 14
/** A thumb that lifts this close to an edge, in pixels, slipped off the screen. */
const SLIP_ZONE = 16
/** How long, in milliseconds, a thumb that slipped off keeps steering, to give it time to land again. */
const SLIP_GRACE = 400

type Point = { x: number; y: number }

/**
 * A joystick wherever a thumb lands on an element.
 *
 * Its middle stays put while the thumb is down, and far enough from the screen's edges that
 * full speed in any direction is still on the screen. A middle that followed the thumb would
 * lead it off the edge.
 */
export class TouchStick {
    /** The middle of the joystick, on the element, while a thumb is down. */
    origin: Point | null = null
    /** Where the thumb is from the middle, as a vector no longer than 1. */
    x = 0
    y = 0
    /** How many more fingers are down besides the thumb. */
    extraFingers = 0
    /** Called when another finger lands while the thumb is down. */
    onExtraFinger = () => {}

    private pointer: number | null = null
    private others = new Set<number>()
    private last: Point = { x: 0, y: 0 }
    private slip: (Point & { until: number }) | null = null

    constructor(
        private element: HTMLElement,
        signal: AbortSignal,
    ) {
        const options = { signal }
        element.addEventListener('pointerdown', this.down, options)
        element.addEventListener('pointermove', this.move, options)
        element.addEventListener('pointerup', this.up, options)
        element.addEventListener('pointercancel', this.up, options)
    }

    /** The way to go, as a vector no longer than 1, or null with no thumb steering. */
    value(now: number): Point | null {
        if (this.origin) return { x: this.x, y: this.y }
        return this.slip && now < this.slip.until ? this.slip : null
    }

    release() {
        this.origin = null
        this.pointer = null
        this.slip = null
        this.others.clear()
        this.extraFingers = 0
        this.x = this.y = 0
    }

    private position(event: PointerEvent): Point {
        const box = this.element.getBoundingClientRect()
        return { x: event.clientX - box.left, y: event.clientY - box.top }
    }

    private down = (event: PointerEvent) => {
        if (event.pointerType === 'mouse') return
        event.preventDefault()

        if (this.pointer !== null) {
            this.others.add(event.pointerId)
            this.extraFingers = this.others.size
            return this.onExtraFinger()
        }

        const at = this.position(event)
        const reach = STICK_RADIUS + EDGE_MARGIN
        const { clientWidth: width, clientHeight: height } = this.element
        this.pointer = event.pointerId
        this.slip = null
        this.origin = {
            x: Math.min(Math.max(at.x, reach), Math.max(width - reach, reach)),
            y: Math.min(Math.max(at.y, reach), Math.max(height - reach, reach)),
        }
        this.point(at)
    }

    private move = (event: PointerEvent) => {
        if (event.pointerId === this.pointer) this.point(this.position(event))
    }

    private up = (event: PointerEvent) => {
        if (event.pointerId !== this.pointer) {
            this.others.delete(event.pointerId)
            this.extraFingers = this.others.size
            return
        }

        const { clientWidth: width, clientHeight: height } = this.element
        const { x, y } = this.last
        const isAtEdge = x < SLIP_ZONE || y < SLIP_ZONE || x > width - SLIP_ZONE || y > height - SLIP_ZONE
        this.slip = isAtEdge && Math.hypot(this.x, this.y) > 0.3 ? { x: this.x, y: this.y, until: performance.now() + SLIP_GRACE } : null
        this.origin = null
        this.pointer = null
        this.x = this.y = 0
    }

    private point(at: Point) {
        if (!this.origin) return
        this.last = at

        const [dx, dy] = [at.x - this.origin.x, at.y - this.origin.y]
        const distance = Math.hypot(dx, dy)
        const travel = Math.min(distance, STICK_RADIUS) / STICK_RADIUS
        const pace = travel < DEAD_ZONE ? 0 : (travel - DEAD_ZONE) / (1 - DEAD_ZONE)
        this.x = distance > 0 ? (dx / distance) * pace : 0
        this.y = distance > 0 ? (dy / distance) * pace : 0
    }
}
