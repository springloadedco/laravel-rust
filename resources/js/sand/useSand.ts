import { RefObject, useEffect, useRef, useState } from 'react'

import { Brush, Tool } from './brush'
import { Sim } from './sim'
import { Hud, SharedWorld } from './world'

/** How often the page around the canvas redraws, in milliseconds. The canvas redraws every frame. */
const HUD_INTERVAL = 250

/** Runs the shared world on a canvas, painting with the tool given, and returns what the page around it shows. */
export function useSand(canvas: RefObject<HTMLCanvasElement | null>, tool: Tool) {
    const [hud, setHud] = useState<Hud | null>(null)
    const [hasFailed, setHasFailed] = useState(false)
    const current = useRef(tool)
    current.current = tool

    useEffect(() => {
        let stop: (() => void) | null = null
        let isCurrent = true

        Sim.load()
            .then((sim) => {
                if (!isCurrent) return

                const element = canvas.current!
                element.width = sim.width
                element.height = sim.height
                const context = element.getContext('2d')!
                const image = context.createImageData(sim.width, sim.height)

                const world = new SharedWorld(sim)
                const brush = new Brush(element, sim, () => current.current)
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

    return { hud, hasFailed }
}
