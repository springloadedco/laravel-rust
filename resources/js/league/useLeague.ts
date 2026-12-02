import { RefObject, useEffect, useRef, useState } from 'react'

import { unlockSound } from '../game/sound'
import { playerKey } from '../game/storage'
import { Controls } from './controls'
import { Hud, League } from './league'
import { Renderer } from './renderer'
import { playLeagueSound } from './sound'

/** How often the page around the canvas redraws, in milliseconds. The canvas redraws every frame. */
const HUD_INTERVAL = 100

/** Runs a match on a canvas, and returns what the page around it shows and the actions it offers. */
export function useLeague(canvas: RefObject<HTMLCanvasElement | null>) {
    const league = useRef<League | null>(null)
    const controls = useRef<Controls | null>(null)
    const [hud, setHud] = useState<Hud | null>(null)

    useEffect(() => {
        const instance = new League(playerKey())
        const input = new Controls(canvas.current!, instance)
        const renderer = new Renderer(canvas.current!, instance, input)
        league.current = instance
        controls.current = input

        const refresh = () => setHud(instance.hud(performance.now()))
        instance.onChange = refresh
        instance.onSound = playLeagueSound
        void instance.start()
        const hudTimer = setInterval(refresh, HUD_INTERVAL)

        // A hidden page stops drawing, so its car would drive on with whatever was held...
        const letGo = () => document.hidden && instance.letGo()
        document.addEventListener('visibilitychange', letGo)

        let last = performance.now()
        let frame = requestAnimationFrame(function draw(now) {
            frame = requestAnimationFrame(draw)
            const dt = Math.min(0.25, Math.max(0, (now - last) / 1000))
            last = now
            input.update()
            instance.advance(now)
            renderer.draw(now, dt)
        })

        return () => {
            cancelAnimationFrame(frame)
            clearInterval(hudTimer)
            document.removeEventListener('visibilitychange', letGo)
            input.detach()
            instance.stop()
        }
    }, [])

    return {
        hud,
        join: (name: string, team: number | null) => {
            unlockSound()
            league.current?.join(name, team)
        },
        leave: () => league.current?.leave(),
        setIsBoosting: (isBoosting: boolean) => {
            if (controls.current) controls.current.isBoostHeld = isBoosting
        },
    }
}
