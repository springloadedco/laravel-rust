import { RefObject, useEffect, useRef, useState } from 'react'

import { Controls } from './controls'
import { Game, Hud } from './game'
import { Renderer } from './renderer'
import { playSound, unlockSound } from './sound'
import { playerKey } from './storage'

/** How often the page around the canvas redraws, in milliseconds. The canvas redraws every frame. */
const HUD_INTERVAL = 100

/** Runs the game on a canvas, and returns what the page around it shows and the actions it offers. */
export function useGame(canvas: RefObject<HTMLCanvasElement | null>) {
    const game = useRef<Game | null>(null)
    const [hud, setHud] = useState<Hud | null>(null)

    useEffect(() => {
        const instance = new Game(playerKey())
        const controls = new Controls(canvas.current!, instance)
        const renderer = new Renderer(canvas.current!, instance, controls)
        game.current = instance

        const refresh = () => setHud(instance.hud(performance.now()))
        instance.onChange = refresh
        instance.onSound = playSound
        instance.connect()
        const hudTimer = setInterval(refresh, HUD_INTERVAL)

        let last = performance.now()
        let frame = requestAnimationFrame(function draw(now) {
            frame = requestAnimationFrame(draw)
            const dt = Math.min(0.05, Math.max(0, (now - last) / 1000))
            last = now
            controls.update()
            instance.advance(now, dt)
            renderer.draw(now, dt)
        })

        return () => {
            cancelAnimationFrame(frame)
            clearInterval(hudTimer)
            controls.detach()
            instance.stop()
        }
    }, [])

    return {
        hud,
        join: (name: string) => {
            unlockSound()
            game.current?.join(name)
        },
        leave: () => game.current?.leave(),
        dash: () => game.current?.startDash(),
    }
}
