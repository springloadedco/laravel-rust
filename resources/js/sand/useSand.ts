import { RefObject, useEffect, useRef, useState } from 'react'

import { Brush, Tool } from './brush'
import { Ghost } from './ghost'
import { Sim } from './sim'
import { Hud, SharedWorld } from './world'

/** How often the page around the canvas redraws, in milliseconds. The canvas redraws every frame. */
const HUD_INTERVAL = 250

type Canvas = RefObject<HTMLCanvasElement | null>

/**
 * Runs the shared world on one canvas and shows strokes as they're made on another laid over it,
 * painting with the tool given. Returns what the page around them shows.
 */
export function useSand(worldCanvas: Canvas, ghostCanvas: Canvas, tool: Tool) {
    const [hud, setHud] = useState<Hud | null>(null)
    const [hasFailed, setHasFailed] = useState(false)
    const [hasPoured, setHasPoured] = useState(false)
    const current = useRef(tool)
    current.current = tool
    const shared = useRef<SharedWorld | null>(null)

    useEffect(() => {
        let stop: (() => void) | null = null
        let isCurrent = true

        Sim.load()
            .then((sim) => {
                if (!isCurrent) return

                const canvas = worldCanvas.current!
                canvas.width = sim.width
                canvas.height = sim.height
                const context = canvas.getContext('2d')!
                const image = context.createImageData(sim.width, sim.height)

                const world = new SharedWorld(sim)
                shared.current = world
                const ghost = new Ghost(ghostCanvas.current!, sim)
                const brush = new Brush(canvas, sim, () => current.current, (path, tool) => {
                    ghost.add(path, tool)
                    setHasPoured(true)
                })
                world.connect()

                // A hidden page stops listening, and gets the world again when it's back...
                const watch = () => (document.hidden ? world.disconnect() : world.connect())
                document.addEventListener('visibilitychange', watch)
                const hudTimer = setInterval(() => setHud(world.hud()), HUD_INTERVAL)

                let last = performance.now()
                let frame = requestAnimationFrame(function draw(now) {
                    frame = requestAnimationFrame(draw)
                    world.advance(Math.min(0.1, Math.max(0, (now - last) / 1000)))
                    last = now

                    if (world.hasWorld) {
                        image.data.set(sim.pixels())
                        context.putImageData(image, 0, 0)
                    }
                    ghost.draw(now)
                })

                stop = () => {
                    cancelAnimationFrame(frame)
                    clearInterval(hudTimer)
                    document.removeEventListener('visibilitychange', watch)
                    brush.detach()
                    world.disconnect()
                }
            })
            .catch(() => isCurrent && setHasFailed(true))

        return () => {
            isCurrent = false
            stop?.()
        }
    }, [])

    /** Vote to turn gravity over, or take the vote back. */
    const vote = (turn: boolean) => {
        const world = shared.current
        if (!world) return

        const voted = world.vote(turn)
        setHud(world.hud())
        voted.then(() => setHud(world.hud()))
    }

    return { hud, hasFailed, hasPoured, vote }
}
