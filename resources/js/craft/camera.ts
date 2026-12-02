export type Vec3 = [number, number, number]

/** Half the camera's field of view, up and down, in radians. */
const HALF_FOV = 0.42
/** Where the camera starts, and goes back to: in front of the logo, a little to its right. */
const YAW = Math.PI - 0.55
const PITCH = 0.6

/**
 * A camera that circles a point on the world, `target`: `yaw` around it, `pitch` above it,
 * `distance` from it. The point moves when the view pans, and toward what's under the cursor
 * when it zooms.
 */
export class Camera {
    yaw = YAW
    pitch = PITCH
    distance: number
    target: Vec3
    /** How wide the view is for its height. A tall one, as on a phone, stands further back to fit the world in. */
    aspect = 1
    readonly minDistance = 10
    readonly maxDistance: number

    constructor(private size: { width: number; height: number; depth: number }) {
        this.maxDistance = Math.max(size.width, size.depth) * 2.4
        this.distance = this.start()
        this.target = this.middle()
    }

    private start() {
        return Math.max(this.size.width, this.size.depth) * 1.05
    }

    private middle(): Vec3 {
        return [this.size.width / 2, this.size.height / 6, this.size.depth / 2]
    }

    /** Back to where it started. */
    reset() {
        this.yaw = YAW
        this.pitch = PITCH
        this.distance = this.start()
        this.target = this.middle()
    }

    turn(yaw: number, pitch: number) {
        this.yaw += yaw
        this.pitch = Math.max(0.08, Math.min(1.5, this.pitch + pitch))
    }

    /** Move the point the camera circles, by this many CSS pixels across and up the screen. */
    pan(dx: number, dy: number, pixelsHigh: number) {
        const { right } = this.basis()
        const across = Math.hypot(right[0], right[2]) || 1
        const ahead: Vec3 = [-right[2] / across, 0, right[0] / across]
        // A pixel moves the ground about as far as it spans at the distance the camera stands...
        const scale = (2 * Math.tan(HALF_FOV) * this.reach()) / Math.max(1, pixelsHigh)
        this.target[0] += (-right[0] / across * dx + ahead[0] * dy) * scale
        this.target[2] += (-right[2] / across * dx + ahead[2] * dy) * scale
        this.clamp()
    }

    /** Move closer by `factor` below 1, or further above it, keeping `toward`, if given, where it is on the screen. */
    zoom(factor: number, toward?: Vec3 | null) {
        const before = this.distance
        this.distance = Math.max(this.minDistance, Math.min(this.maxDistance, this.distance * factor))
        const actual = this.distance / before
        if (toward) {
            for (let axis = 0; axis < 3; axis++) this.target[axis] = toward[axis] + (this.target[axis] - toward[axis]) * actual
            this.clamp()
        }
    }

    private clamp() {
        const { width, height, depth } = this.size
        this.target = [Math.max(0, Math.min(width, this.target[0])), Math.max(0, Math.min(height / 2, this.target[1])), Math.max(0, Math.min(depth, this.target[2]))]
    }

    /** How far the eye stands from the point it circles, for this shape of view. */
    private reach() {
        return this.distance * Math.max(1, 1 / this.aspect) ** 0.75
    }

    /** Where the camera is, and which ways are ahead, right and up from it. */
    basis() {
        const target = this.target
        const distance = this.reach()
        const eye: Vec3 = [
            target[0] + Math.cos(this.pitch) * Math.sin(this.yaw) * distance,
            target[1] + Math.sin(this.pitch) * distance,
            target[2] + Math.cos(this.pitch) * Math.cos(this.yaw) * distance,
        ]
        const forward = normalize([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]])
        const right = normalize(cross(forward, [0, 1, 0]))
        const up = cross(right, forward)

        return { eye, forward, right, up, tan: Math.tan(HALF_FOV) }
    }

    /** The direction through a point on the screen, from -1 to 1 across and up, for a view this wide for its height. */
    ray(x: number, y: number, aspect: number): { eye: Vec3; direction: Vec3 } {
        this.aspect = aspect
        const { eye, forward, right, up, tan } = this.basis()
        const along = (axis: number) => forward[axis] + x * aspect * tan * right[axis] + y * tan * up[axis]

        return { eye, direction: normalize([along(0), along(1), along(2)]) }
    }
}

function cross(a: Vec3, b: Vec3): Vec3 {
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

function normalize(v: Vec3): Vec3 {
    const length = Math.hypot(...v)
    return [v[0] / length, v[1] / length, v[2] / length]
}

export type Hit = { cell: Vec3; normal: Vec3; kind: number }

/**
 * The first cell a ray meets in the world, and the face it meets it on, stepping from cell to cell
 * as the page's shader does. Cells are x fastest, then z, then y.
 */
export function pick(cells: Uint8Array, size: { width: number; height: number; depth: number }, eye: Vec3, direction: Vec3): Hit | null {
    const bounds: Vec3 = [size.width, size.height, size.depth]

    // Where the ray enters the world's box...
    let near = 0
    let far = Infinity
    for (let axis = 0; axis < 3; axis++) {
        if (Math.abs(direction[axis]) < 1e-9) {
            if (eye[axis] < 0 || eye[axis] > bounds[axis]) return null
            continue
        }
        let a = -eye[axis] / direction[axis]
        let b = (bounds[axis] - eye[axis]) / direction[axis]
        if (a > b) [a, b] = [b, a]
        near = Math.max(near, a)
        far = Math.min(far, b)
    }
    if (near > far) return null

    const start = near + 1e-4
    const cell = [0, 1, 2].map((axis) => Math.min(bounds[axis] - 1, Math.max(0, Math.floor(eye[axis] + direction[axis] * start)))) as Vec3
    const step = direction.map((d) => (d > 0 ? 1 : -1)) as Vec3
    const delta = direction.map((d) => Math.abs(1 / d)) as Vec3
    const next = [0, 1, 2].map((axis) => {
        const edge = cell[axis] + (step[axis] > 0 ? 1 : 0)
        return (edge - eye[axis]) / direction[axis]
    }) as Vec3
    let normal: Vec3 = [0, 0, 0]
    // The face the ray came in by, on the box...
    for (let axis = 0; axis < 3; axis++) {
        const entry = (step[axis] > 0 ? 0 : bounds[axis]) - eye[axis]
        if (Math.abs(entry / direction[axis] - near) < 1e-6) normal = axis === 0 ? [-step[0], 0, 0] : axis === 1 ? [0, -step[1], 0] : [0, 0, -step[2]]
    }

    for (let steps = 0; steps < bounds[0] + bounds[1] + bounds[2]; steps++) {
        const kind = cells[(cell[1] * size.depth + cell[2]) * size.width + cell[0]]
        // Water is see-through: a press goes through it to what's beneath...
        if (kind !== 0 && kind !== 9) return { cell: [...cell] as Vec3, normal, kind }

        const axis = next[0] < next[1] ? (next[0] < next[2] ? 0 : 2) : next[1] < next[2] ? 1 : 2
        cell[axis] += step[axis]
        if (cell[axis] < 0 || cell[axis] >= bounds[axis]) return null
        next[axis] += delta[axis]
        normal = [0, 0, 0]
        normal[axis] = -step[axis]
    }

    return null
}
