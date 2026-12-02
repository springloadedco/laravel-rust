import { Head } from '@inertiajs/react'
import { CSSProperties, useEffect, useRef, useState } from 'react'

import css from '../../css/game.css?inline'
import { track } from '../exhibits/fathom'
import { JoinCard } from '../game/components/JoinCard'
import { Leaderboard } from '../game/components/Leaderboard'
import { ResultCard } from '../game/components/ResultCard'
import { RoundBar } from '../game/components/RoundBar'
import { Stats } from '../game/protocol'
import { isSoundMuted, setSoundMuted } from '../game/sound'
import { store, stored } from '../game/storage'
import { useGame } from '../game/useGame'

type Props = { maxName: number; summary: Stats | null }

export default function GamePage({ maxName, summary }: Props) {
    const canvas = useRef<HTMLCanvasElement>(null)
    const { hud, join, leave, dash } = useGame(canvas)
    const [name, setName] = useState(() => stored('name') ?? '')
    const [isMuted, setIsMuted] = useState(isSoundMuted)
    const [isTouch] = useState(() => matchMedia('(pointer: coarse)').matches)

    const stats = hud?.stats ?? summary
    const isPlaying = hud?.isPlaying ?? false
    const isHatching = !!hud && hud.isRunning && hud.hatchesIn > 0
    const result = hud && isPlaying && !hud.isRunning ? hud.result : null
    const hasCard = !isPlaying || !!result

    useEffect(() => {
        if (result) track('Finish Crab Tag round')
    }, [result])

    // Esc leaves the round, back to the card to play again or go to another exhibit.
    useEffect(() => {
        if (!isPlaying) return
        const onKey = (event: KeyboardEvent) => event.key === 'Escape' && leave()
        window.addEventListener('keydown', onKey)
        return () => window.removeEventListener('keydown', onKey)
    }, [isPlaying])

    const play = (chosen: string) => {
        track('Join Crab Tag')
        store('name', chosen)
        setName(chosen)
        join(chosen)
    }

    const toggleSound = () => {
        setSoundMuted(!isMuted)
        setIsMuted(!isMuted)
    }

    return (
        <main className={hasCard ? 'game surface-white has-card' : 'game surface-white'}>
            <Head title="Crab Tag · Laravel Rust" />
            <style>{css}</style>
            <canvas ref={canvas} />

            {hud && (
                <div className="hud">
                    <RoundBar
                        crabs={hud.crabs}
                        artisans={hud.artisans}
                        secondsLeft={hud.secondsLeft}
                        isRunning={hud.isRunning}
                    />

                    {isPlaying && hud.isRunning && !isHatching && (
                        <p key={hud.isCrab ? 'crab' : 'artisan'} className={hud.isCrab ? 'role is-crab' : 'role'}>
                            {hud.isCrab
                                ? `${hud.pinchedBy ? `${hud.pinchedBy} pinched you. ` : ''}You're a crab. Pinch someone!`
                                : "You're an artisan. Run from the crabs!"}
                        </p>
                    )}

                    {isHatching && (
                        <p className="hatching">
                            {isPlaying && hud.isCrab ? "You're a crab this round. You hatch in" : 'The crabs hatch in'}
                            <strong>{Math.ceil(hud.hatchesIn)}</strong>
                        </p>
                    )}

                    {isPlaying && !result && (
                        <button className="leave" onClick={leave}>
                            ← Leave
                            {!isTouch && <small>Esc</small>}
                        </button>
                    )}

                    <ul className="feed">
                        {hud.feed.map((item) => (
                            <li key={item.id} className={item.isMine ? 'is-mine' : ''}>
                                {item.text}
                            </li>
                        ))}
                    </ul>

                    {isPlaying && hud.isRunning && (
                        <aside className="side-board">
                            <h3>Most points</h3>
                            <Leaderboard leaders={stats?.leaders ?? []} limit={5} myName={name} />
                        </aside>
                    )}

                    <button className="sound" onClick={toggleSound} aria-pressed={!isMuted}>
                        {isMuted ? 'Sound off' : 'Sound on'}
                    </button>

                    {hud.status !== 'open' && <p className="connection">Reconnecting…</p>}

                    {isPlaying && hud.isRunning && (
                        <button
                            className={hud.dashCharge >= 1 ? 'dash is-ready' : 'dash'}
                            style={{ '--charge': hud.dashCharge } as CSSProperties}
                            aria-disabled={hud.dashCharge < 1}
                            onPointerDown={(event) => {
                                event.preventDefault()
                                dash()
                            }}
                        >
                            Dash
                            {!isTouch && <small>Space</small>}
                        </button>
                    )}

                    {isPlaying && hud.isRunning && stats && (
                        <p className="status-line">
                            {(stats.people + stats.bots).toLocaleString()} players · one Rust process ·{' '}
                            {stats.tickMicros.toLocaleString()} µs a tick · {(stats.memory / 1024 / 1024).toFixed(0)} MB ·{' '}
                            {hud.ping} ms ping
                        </p>
                    )}

                    {!isPlaying && (
                        <JoinCard
                            defaultName={name}
                            maxLength={maxName}
                            isFull={hud.isFull}
                            isTouch={isTouch}
                            stats={stats}
                            onJoin={play}
                        />
                    )}

                    {result && (
                        <ResultCard
                            result={result}
                            gain={hud.gain}
                            stats={stats}
                            ping={hud.ping}
                            myName={name}
                            secondsLeft={hud.secondsLeft}
                            onLeave={leave}
                        />
                    )}
                </div>
            )}
        </main>
    )
}
