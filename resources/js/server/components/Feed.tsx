import { useLayoutEffect, useRef, useState } from 'react'

import { count, milliseconds } from '../../exhibits/format'
import { useEventStream } from '../../exhibits/useEventStream'
import { Life } from '../types'

const SHOWN = 12
/** The bar of a server that lived this long, in microseconds, fills its row. */
const FULL_BAR = 15_000

type Props = { mine: number }

/** Rows that move when a new one arrives above them glide from where they were, instead of jumping. */
function useGlidingRows(lives: Life[] | null) {
    const list = useRef<HTMLOListElement>(null)
    const tops = useRef(new Map<string, number>())

    useLayoutEffect(() => {
        const rows = [...(list.current?.children ?? [])] as HTMLElement[]
        const glides = matchMedia('(prefers-reduced-motion: no-preference)').matches

        for (const row of rows) {
            const was = tops.current.get(row.dataset.key!)
            if (glides && was !== undefined && was !== row.offsetTop) {
                row.animate({ translate: [`0 ${was - row.offsetTop}px`, '0 0'] }, { duration: 600, easing: 'cubic-bezier(0.16, 1, 0.3, 1)' })
            }
        }

        tops.current = new Map(rows.map((row) => [row.dataset.key!, row.offsetTop]))
    }, [lives])

    return list
}

/** Every server as it dies, newest first, on a request to the host that stays open. */
export function Feed({ mine }: Props) {
    const [lives, setLives] = useState<Life[] | null>(null)
    const [shortest, setShortest] = useState<Life | null>(null)
    const list = useGlidingRows(lives)

    useEventStream<{ recent: Life[]; life: Life; shortest: Life }>('/server/feed', {
        shortest: setShortest,
        recent: (recent) => setLives([...recent].reverse()),
        life: (life) => setLives((lives) => [life, ...(lives ?? [])].slice(0, SHOWN)),
    })

    return (
        <section className="feed">
            <h2>Everyone's servers</h2>
            <p className="note">Each row is a visit to this page. New ones arrive as they die.</p>

            {/* One line, whatever it says, so the rows below it never move for it. */}
            <p className="shortest">
                {lives === null ? (
                    <span className="note">Listening…</span>
                ) : lives.length === 0 ? (
                    <span className="note">None yet. Yours will be the first.</span>
                ) : shortest ? (
                    <>
                        {shortest.number === mine ? 'Yours is the shortest life so far: ' : `Shortest life so far: #${count(shortest.number)}, `}
                        <strong>{milliseconds(shortest.exited)} ms</strong>.
                    </>
                ) : (
                    '\u00a0'
                )}
            </p>

            <ol ref={list}>
                {lives?.map((life) => (
                    <li key={`${life.number}-${life.pid}`} data-key={`${life.number}-${life.pid}`} className={life.number === mine ? 'is-mine' : undefined}>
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
