import { useState } from 'react'

import { count, milliseconds } from '../../exhibits/format'
import { useEventStream } from '../../exhibits/useEventStream'
import { Life } from '../types'

const SHOWN = 12
/** The bar of a server that lived this long, in microseconds, fills its row. */
const FULL_BAR = 15_000

type Props = { mine: number }

/** Every server as it dies, newest first, on a request to the host that stays open. */
export function Feed({ mine }: Props) {
    const [lives, setLives] = useState<Life[] | null>(null)
    const [shortest, setShortest] = useState<Life | null>(null)

    useEventStream<{ recent: Life[]; life: Life; shortest: Life }>('/server/feed', {
        shortest: setShortest,
        recent: (recent) => setLives([...recent].reverse()),
        life: (life) => setLives((lives) => [life, ...(lives ?? [])].slice(0, SHOWN)),
    })

    return (
        <section className="feed">
            <h2>Everyone's servers</h2>
            <p className="note">Each row is a visit to this page. New ones arrive as they die.</p>

            {shortest && (
                <p className="shortest">
                    {shortest.number === mine ? 'Yours is the shortest life so far: ' : `Shortest life so far: #${count(shortest.number)}, `}
                    <strong>{milliseconds(shortest.exited)} ms</strong>.
                </p>
            )}

            {lives === null && <p className="note">Listening…</p>}
            {lives?.length === 0 && <p className="note">None yet. Yours will be the first.</p>}

            <ol>
                {lives?.map((life) => (
                    <li key={`${life.number}-${life.pid}`} className={life.number === mine ? 'is-mine' : undefined}>
                        <span className="feed-number">#{count(life.number)}</span>
                        <span className="feed-bar">
                            <i style={{ width: `${Math.min(100, (life.exited / FULL_BAR) * 100)}%` }} />
                        </span>
                        <span className="feed-lived">{milliseconds(life.exited)} ms</span>
                        {life.number === mine && <span className="feed-yours">yours</span>}
                    </li>
                ))}
            </ol>
        </section>
    )
}
