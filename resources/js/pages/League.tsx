import { Head } from '@inertiajs/react'
import { CSSProperties, useEffect, useRef, useState } from 'react'

import shared from '../../css/game.css?inline'
import css from '../../css/league.css?inline'
import { track } from '../exhibits/fathom'
import { isSoundMuted, setSoundMuted } from '../game/sound'
import { store, stored } from '../game/storage'
import { JoinCard } from '../league/components/JoinCard'
import { LeagueTable } from '../league/components/LeagueTable'
import { ResultCard } from '../league/components/ResultCard'
import { Scoreboard } from '../league/components/Scoreboard'
import { Goal, Stats, TEAMS } from '../league/league'
import { PHASE } from '../league/sim'
import { useLeague } from '../league/useLeague'

type Props = { maxName: number; summary: Stats | null }

/** Who scored and set it up, and how fast the ball went in. The ball's speed reads as about a tenth of it in km/h. */
function goalDetails({ scorer, assist, isMine, speed }: Goal) {
    const who = scorer === null ? 'An own goal' : isMine ? null : scorer
    return [who, assist && `set up by ${assist}`, `${Math.round(speed / 10)} km/h`].filter(Boolean).join(' · ')
}

export default function LeaguePage({ maxName, summary }: Props) {
    const canvas = useRef<HTMLCanvasElement>(null)
    const { hud, join, leave, setIsBoosting } = useLeague(canvas)
    const [name, setName] = useState(() => stored('name') ?? '')
    const [isMuted, setIsMuted] = useState(isSoundMuted)
    const [isTouch] = useState(() => matchMedia('(pointer: coarse)').matches)

    const stats = hud?.stats ?? summary
    const isPlaying = hud?.isPlaying ?? false
    const result = hud && isPlaying && hud.phase === PHASE.over ? hud.result : null
    const hasCard = !isPlaying || !!result
    const myTeam = hud?.team ?? null

    useEffect(() => {
        if (result) track('Finish Crate League match')
    }, [result])

    // Esc leaves the match, back to the card to pick a team or go to another exhibit.
    useEffect(() => {
        if (!isPlaying) return
        const onKey = (event: KeyboardEvent) => event.key === 'Escape' && leave()
        window.addEventListener('keydown', onKey)
        return () => window.removeEventListener('keydown', onKey)
    }, [isPlaying])

    const play = (chosen: string, team: number | null) => {
        track('Join Crate League')
        store('name', chosen)
        setName(chosen)
        join(chosen, team)
    }

    const toggleSound = () => {
        setSoundMuted(!isMuted)
        setIsMuted(!isMuted)
    }

    return (
        <main className={hasCard ? 'game surface-white has-card' : 'game surface-white'}>
            <Head title="Crate League · Laravel Rust" />
            <style>{shared}</style>
            <style>{css}</style>
            <canvas ref={canvas} />

            {hud && (
                <div className="hud">
                    {hud.isReady && (
                        <Scoreboard score={hud.score} secondsLeft={hud.clock} isOvertime={hud.isOvertime} myTeam={myTeam} />
                    )}

                    {myTeam !== null && !hasCard && (
                        <p key={myTeam} className="role" style={{ background: TEAMS[myTeam].color, color: TEAMS[myTeam].ink }}>
                            You play for {TEAMS[myTeam].name}. Shoot at the {TEAMS[1 - myTeam].name} goal!
                        </p>
                    )}

                    {hud.isReady && hud.phase === PHASE.kickoff && !hasCard && (
                        <p className="hatching">
                            Kickoff in
                            <strong>{Math.ceil(hud.phaseSeconds * 2)}</strong>
                        </p>
                    )}

                    {hud.goal && hud.phase !== PHASE.over && (
                        <p key={hud.goal.at} className="goal" style={{ '--team': TEAMS[hud.goal.team].color, '--team-ink': TEAMS[hud.goal.team].ink } as CSSProperties}
                        >
                            <strong>{hud.goal.isMine ? 'You scored!' : `${TEAMS[hud.goal.team].name} scores!`}</strong>
                            <span>{goalDetails(hud.goal)}</span>
                        </p>
                    )}

                    {isPlaying && !result && (
                        <>
                            <button className="leave" onClick={leave}>
                                ← Leave
                                {!isTouch && <small>Esc</small>}
                            </button>
                            <aside className="side-board">
                                <h3>League table</h3>
                                <LeagueTable leaders={stats?.leaders ?? []} limit={3} myName={name} />
                            </aside>
                        </>
                    )}

                    <button className="sound" onClick={toggleSound} aria-pressed={!isMuted}>
                        {isMuted ? 'Sound off' : 'Sound on'}
                    </button>

                    {hud.status !== 'open' && <p className="connection">Reconnecting…</p>}

                    {isPlaying && !result && (
                        <button
                            className={hud.boost > 0 ? 'boost is-ready' : 'boost'}
                            style={{ '--charge': hud.boost / 100 } as CSSProperties}
                            onPointerDown={(event) => {
                                event.preventDefault()
                                setIsBoosting(true)
                            }}
                            onPointerUp={() => setIsBoosting(false)}
                            onPointerCancel={() => setIsBoosting(false)}
                            onPointerLeave={() => setIsBoosting(false)}
                            onContextMenu={(event) => event.preventDefault()}
                        >
                            Boost
                            <small>{isTouch ? `${Math.round(hud.boost)}` : 'Space'}</small>
                        </button>
                    )}

                    {isPlaying && !result && stats && (
                        <p className="status-line">
                            {stats.matches.toLocaleString()} {stats.matches === 1 ? 'match' : 'matches'} · one Rust process ·{' '}
                            {stats.tickMicros.toLocaleString()} µs a tick · {(stats.memory / 1024 / 1024).toFixed(0)} MB · {hud.ping} ms
                            ping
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
                            stats={stats}
                            ping={hud.ping}
                            mySeat={hud.me}
                            myName={name}
                            secondsLeft={hud.phaseSeconds}
                            onLeave={leave}
                        />
                    )}
                </div>
            )}
        </main>
    )
}
