export type Vec3 = [number, number, number]

/** Half the camera's field of view, up and down, in radians. */
const HALF_FOV = 0.42

/** A camera that circles the middle of the world: `yaw` around it, `pitch` above it, `distance` from it. */
export class Camera {
    /** In front of the logo, a little to its right. */
    yaw = Math.PI - 0.55
    pitch = 0.55
    distance: number
    /** How wide the view is for its height. A tall one, as on a phone, stands further back to fit the world in. */
    aspect = 1
    readonly minDistance: number
    readonly maxDistance: number

    constructor(private size: { width: number; height: number; depth: number }) {
        const across = Math.max(size.width, size.depth)
        this.distance = across * 1.1
        this.minDistance = across * 0.45
        this.maxDistance = across * 2.6
    }

    turn(yaw: number, pitch: number) {
        this.yaw += yaw
        this.pitch = Math.max(0.08, Math.min(1.5, this.pitch + pitch))
    }

    zoom(factor: number) {
        this.distance = Math.max(this.minDistance, Math.min(this.maxDistance, this.distance * factor))
    }

    /** Where the camera is, and which ways are ahead, right and up from it. */
    basis() {
        const { width, height, depth } = this.size
        const target: Vec3 = [width / 2, height / 5, depth / 2]
        const distance = this.distance * Math.max(1, 1 / this.aspect) ** 0.75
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
        if (kind !== 0) return { cell: [...cell] as Vec3, normal, kind }

        const axis = next[0] < next[1] ? (next[0] < next[2] ? 0 : 2) : next[1] < next[2] ? 1 : 2
        cell[axis] += step[axis]
        if (cell[axis] < 0 || cell[axis] >= bounds[axis]) return null
        next[axis] += delta[axis]
        normal = [0, 0, 0]
        normal[axis] = -step[axis]
    }

    return null
}
