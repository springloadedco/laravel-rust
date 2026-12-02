import { useEffect, useState } from 'react'

import { count, milliseconds } from '../../exhibits/format'
import { Life, Server } from '../types'

type Props = { server: Server; life: Life | null }

/** A phase gets its name on the track when it is at least this share of the life. */
const NAMED_FROM = 0.2

/** The replay runs this many times slower than life, or less for a long life, so that it's over within LONGEST seconds. */
const SLOWDOWNS = [1000, 500, 250, 100, 50, 25, 10]
const LONGEST = 12

function slowdownFor(life: Life) {
    return SLOWDOWNS.find((slowdown) => (life.exited / 1_000_000) * slowdown <= LONGEST) ?? 10
}

/** Play back a life of `duration` microseconds, and return how far into it the replay is. */
function useReplay(duration: number, slowdown: number) {
    const [at, setAt] = useState(0)
    const [run, setRun] = useState(0)

    useEffect(() => {
        if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
            setAt(duration)
            return
        }

        const began = performance.now()
        let frame = requestAnimationFrame(function step(now) {
            const reached = Math.min(((now - began) * 1000) / slowdown, duration)
            setAt(reached)

            if (reached < duration) frame = requestAnimationFrame(step)
        })

        return () => cancelAnimationFrame(frame)
    }, [duration, slowdown, run])

    return { at, isOver: at >= duration, replay: () => setRun(run + 1) }
}

/** The moments of a life, each with its time once the host has said it. A server that didn't time its routes has no such moment. */
function moments(server: Server, life: Life | null) {
    const seen = [
        { at: 0, label: 'The host asked for a new server', by: 'host' },
        { at: life?.spawned ?? null, label: 'The process existed', by: 'host' },
        { at: server.started, label: 'Its main() began', by: 'server' },
        { at: server.routed, label: 'Config loaded, routes registered', by: 'server' },
        { at: life?.listening ?? null, label: 'Listening on its own port', by: 'host' },
        { at: server.asked, label: 'Your request reached its handler', by: 'server' },
        { at: life?.answered ?? null, label: 'This page was back at the host', by: 'host' },
        { at: life?.exited ?? null, label: 'Told to stop, and gone', by: 'host' },
    ]

    return seen.filter((moment) => moment.at !== null || moment.by === 'host')
}

function phases(life: Life) {
    return [
        { name: 'Created', length: life.spawned },
        { name: 'Booting', length: life.listening - life.spawned },
        { name: 'Serving', length: life.answered - life.listening },
        { name: 'Stopping', length: life.exited - life.answered },
    ]
}

/**
 * The server's whole life, played back slowly enough to watch. It has its whole shape before the
 * host has said how the server lived, so nothing below it moves when the life arrives.
 */
export function Replay({ server, life }: Props) {
    const slowdown = life ? slowdownFor(life) : null
    const { at, isOver, replay } = useReplay(life?.exited ?? 0, slowdown ?? SLOWDOWNS[0])
    const isPlayed = life !== null && isOver

    return (
        <section className="replay">
            <header>
                {/* The longest heading holds its place, so the shorter one doesn't wrap differently. */}
                <h2 className="holds">
                    <span>{slowdown ? `Its whole life, ${count(slowdown)} times slower` : 'Its whole life, slowed down'}</span>
                    <span aria-hidden="true">Its whole life, {count(SLOWDOWNS[0])} times slower</span>
                </h2>
                <output className="clock">{(at / 1000).toFixed(3)} ms</output>
            </header>

            {/* Empty until the host has said how long each phase took: phases that arrive don't move anything. */}
            <div className="track" aria-hidden="true">
                {life &&
                    phases(life).map((phase) => (
                        <span key={phase.name} className="phase" style={{ flexGrow: phase.length }}>
                            {phase.length / life.exited > NAMED_FROM && <i>{phase.name}</i>}
                        </span>
                    ))}
                {life && <span className="played" style={{ width: `${(at / life.exited) * 100}%` }} />}
            </div>

            <ol className="moments">
                {moments(server, life).map((moment) => (
                    <li key={moment.label} className={life && moment.at !== null && at >= moment.at ? `is-past by-${moment.by}` : `by-${moment.by}`}>
                        <time>{moment.at === null ? '…' : `${milliseconds(moment.at)} ms`}</time>
                        <span>{moment.label}</span>
                    </li>
                ))}
            </ol>

            <p className="note">
                <i className="key by-server" /> timed by the server itself. <i className="key by-host" /> timed by the host that
                started it.
            </p>

            {/* Always in its place, and shown once there's a replay to watch again. */}
            <button className={isPlayed ? 'secondary' : 'secondary is-waiting'} onClick={replay} disabled={!isPlayed}>
                Watch again
            </button>
        </section>
    )
}
