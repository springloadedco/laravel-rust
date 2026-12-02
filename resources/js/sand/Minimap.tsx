import { RefObject, useEffect, useRef } from 'react'

type Props = {
    world: RefObject<HTMLCanvasElement | null>
    /** How far across the world the view is, from 0 at its left edge to 1 at its right. */
    pan: number
    /** How much of the world's width the view shows, from 0 to 1. */
    shows: number
    onPan: (pan: number) => void
}

/**
 * The whole world, small, with the part on screen marked. On a phone held upright the world is
 * wider than the screen, and dragging here moves across it. Drags on the world itself pour.
 */
export function Minimap({ world, pan, shows, onPan }: Props) {
    const canvas = useRef<HTMLCanvasElement>(null)

    useEffect(() => {
        const context = canvas.current!.getContext('2d')!
        let frame = requestAnimationFrame(function draw() {
            frame = requestAnimationFrame(draw)
            const source = world.current
            if (!source?.width) return

            if (canvas.current!.width !== source.width) {
                canvas.current!.width = source.width
                canvas.current!.height = source.height
            }
            context.drawImage(source, 0, 0)
        })

        return () => cancelAnimationFrame(frame)
    }, [world])

    const move = (event: React.PointerEvent<HTMLDivElement>) => {
        if (event.type === 'pointermove' && !event.currentTarget.hasPointerCapture(event.pointerId)) return
        if (event.type === 'pointerdown') event.currentTarget.setPointerCapture(event.pointerId)

        const box = event.currentTarget.getBoundingClientRect()
        const at = (event.clientX - box.left) / box.width
        onPan(Math.max(0, Math.min(1, (at - shows / 2) / (1 - shows))))
    }

    return (
        <div className="sand-minimap" role="presentation" onPointerDown={move} onPointerMove={move}>
            <canvas ref={canvas} aria-hidden="true" />
            <span style={{ width: `${shows * 100}%`, left: `${pan * (1 - shows) * 100}%` }} />
        </div>
    )
}
