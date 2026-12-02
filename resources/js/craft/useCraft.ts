import { RefObject, useEffect, useRef, useState } from 'react'

import { Camera, Hit, Vec3, pick } from './camera'
import { Controls, Press } from './controls'
import { Renderer } from './renderer'
import { Sim } from './sim'
import { Hud, SharedWorld } from './world'

/** How often the page around the canvas redraws, in milliseconds. The canvas redraws every frame. */
const HUD_INTERVAL = 250
const EMPTY = 0
const SAND = 8
const WATER = 9
const FLOOR = 10
const LOGO = 11
const SPRINGLOADED = 12
/** What nobody can take away. */
const FIXED = [FLOOR, LOGO, SPRINGLOADED]
/** Sand and water are let go from up to this many cells above where they're aimed, so they fall. */
const DROP = 4

/**
 * Runs the shared world on a canvas, building with the kind given (0 erases). Returns what the
 * page around it shows.
 */
export function useCraft(canvasRef: RefObject<HTMLCanvasElement | null>, kind: number) {
    const [hud, setHud] = useState<Hud | null>(null)
    const [hasFailed, setHasFailed] = useState(false)
    const [hasBuilt, setHasBuilt] = useState(false)
    const current = useRef(kind)
    current.current = kind

    useEffect(() => {
        let stop: (() => void) | null = null
        let isCurrent = true

        Sim.load()
            .then((sim) => {
                if (!isCurrent) return

                const canvas = canvasRef.current!
                const size = { width: sim.width, height: sim.height, depth: sim.depth }
                const camera = new Camera(size)
                const renderer = new Renderer(canvas, sim, camera)
                const world = new SharedWorld(sim)
                let hover: { x: number; y: number } | null = null

                const aim = (at: { x: number; y: number }) => {
                    const { eye, direction } = camera.ray(at.x, at.y, canvas.clientWidth / canvas.clientHeight)
                    return pick(sim.cells(), size, eye, direction)
                }

                const press = (press: Press) => {
                    if (!world.hasWorld) return
                    const hit = aim(press)
                    const edit = hit && plan(sim, hit, press.isErasing ? EMPTY : current.current)
                    if (!edit) return

                    setHasBuilt(true)
                    fetch('/api/cratecraft/edits', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
                        body: JSON.stringify({ edits: edit }),
                    }).catch(() => {})
                }

                // Where on the world a point on the screen lands, for zooming toward it...
                const pointAt = (at: { x: number; y: number }) => {
                    const { eye, direction } = camera.ray(at.x, at.y, canvas.clientWidth / canvas.clientHeight)
                    const hit = pick(sim.cells(), size, eye, direction)
                    return hit ? ([hit.cell[0] + 0.5, hit.cell[1] + 0.5, hit.cell[2] + 0.5] as Vec3) : null
                }
                const controls = new Controls(
                    canvas,
                    camera,
                    () => current.current === SAND || current.current === WATER,
                    pointAt,
                    press,
                    (at) => (hover = at),
                )
                world.connect()

                // A hidden page stops listening, and gets the world again when it's back...
                const watch = () => (document.hidden ? world.disconnect() : world.connect())
                document.addEventListener('visibilitychange', watch)
                const hudTimer = setInterval(() => setHud(world.hud()), HUD_INTERVAL)

                let last = performance.now()
                let frame = requestAnimationFrame(function draw(now) {
                    frame = requestAnimationFrame(draw)
                    const elapsed = now - last
                    world.advance(Math.min(0.1, Math.max(0, elapsed / 1000)))
                    last = now
                    controls.frame()

                    if (!world.hasWorld) return
                    const hit = hover && aim(hover)
                    const isErasing = current.current === EMPTY
                    renderer.cursor = hit && (!isErasing || !FIXED.includes(hit.kind)) ? { cell: hit.cell, normal: hit.normal, isErasing } : null
                    renderer.upload()
                    renderer.draw(now, elapsed)
                })

                stop = () => {
                    cancelAnimationFrame(frame)
                    clearInterval(hudTimer)
                    document.removeEventListener('visibilitychange', watch)
                    controls.detach()
                    world.disconnect()
                }
            })
            .catch(() => isCurrent && setHasFailed(true))

        return () => {
            isCurrent = false
            stop?.()
        }
    }, [])

    return { hud, hasFailed, hasBuilt }
}

/** The edit a press on a cell makes, as its kind, x, y and z, or nothing when it would change nothing. */
function plan(sim: Sim, hit: Hit, kind: number): number[] | null {
    const cells = sim.cells()
    const at = ([x, y, z]: Vec3) => cells[(y * sim.depth + z) * sim.width + x]
    const inside = ([x, y, z]: Vec3) => x >= 0 && z >= 0 && y >= 1 && x < sim.width && y < sim.height && z < sim.depth

    if (kind === EMPTY) {
        return FIXED.includes(hit.kind) ? null : [EMPTY, ...hit.cell]
    }

    const next: Vec3 = [hit.cell[0] + hit.normal[0], hit.cell[1] + hit.normal[1], hit.cell[2] + hit.normal[2]]
    if (!inside(next)) return null

    // Sand and water are let go from a little above, where it's open, so they fall where they're aimed...
    if (kind === SAND || kind === WATER) {
        for (let lift = 0; lift < DROP; lift++) {
            const above: Vec3 = [next[0], next[1] + 1, next[2]]
            if (!inside(above) || at(above) !== EMPTY) break
            next[1]++
        }
    }

    return [kind, ...next]
}
