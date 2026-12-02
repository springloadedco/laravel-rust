import { Ref } from 'react'

import { track } from '../../exhibits/fathom'
import { count, milliseconds } from '../../exhibits/format'
import { Life, Server } from '../types'

type Props = { ref: Ref<HTMLElement>; server: Server; life: Life | null; isLifeMissing: boolean; isBooting: boolean; onBoot: () => void }

function bornAt(life: Life) {
    const born = new Date(life.bornAt)
    const time = born.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })

    return `${born.toLocaleDateString([], { year: 'numeric', month: 'short', day: 'numeric' })}, ${time}`
}

function share(server: Server, life: Life) {
    const text = `Laravel booted a whole server just for me. Server #${count(server.number)} lived ${milliseconds(life.exited)} ms.`
    const url = `${location.origin}/server`

    return `https://twitter.com/intent/tweet?text=${encodeURIComponent(text)}&url=${encodeURIComponent(url)}`
}

/**
 * The server's birth certificate: its number, how long it lived, and what the host recorded. Every
 * fact has its row from the start, so the certificate keeps its size while the host is asked, and
 * when another server takes its place.
 */
export function Certificate({ ref, server, life, isLifeMissing, isBooting, onBoot }: Props) {
    // Not a string, so the value that arrives is a new node rather than text that changed under the same one.
    const unknown = <span>{isLifeMissing ? 'No record' : '…'}</span>
    const facts = [
        { name: 'Born', value: life ? bornAt(life) : unknown },
        { name: 'Process', value: `pid ${server.pid}` },
        { name: 'Most memory held', value: life ? (life.peakKilobytes === null ? 'Not reported' : `${(life.peakKilobytes / 1024).toFixed(1)} MB`) : unknown },
        { name: 'Ended', value: life ? (life.exitCode === 0 ? 'Stopped, exit code 0' : 'Stopped by a signal') : unknown },
        { name: 'Waited its turn', value: life ? (life.queued > 1000 ? `${milliseconds(life.queued)} ms` : 'No') : unknown },
    ]

    return (
        <section ref={ref} className="certificate surface-blossom">
            <span className="eyebrow">Certificate of birth and death</span>
            <h1 data-roll="0">Server #{count(server.number)}</h1>

            <p className="lived" data-roll="1">
                {life ? (
                    <>
                        Lived <strong>{milliseconds(life.exited)} ms</strong>.
                    </>
                ) : !isLifeMissing ? (
                    // Its own nodes, so the line that replaces it is new rather than text that moved.
                    <span>
                        Lived <strong>…</strong>.
                    </span>
                ) : (
                    <>
                        Answered you after <strong>{milliseconds(server.asked)} ms</strong>.
                    </>
                )}
                <br />
                Served one person: you.
            </p>

            <dl>
                {facts.map((fact) => (
                    <div key={fact.name}>
                        <dt>{fact.name}</dt>
                        <dd data-roll="2">{fact.value}</dd>
                    </div>
                ))}
            </dl>

            <div className="actions">
                <button
                    className="primary"
                    aria-busy={isBooting}
                    onClick={() => {
                        if (isBooting) return

                        track('Boot another server')
                        onBoot()
                    }}
                >
                    Boot another
                </button>
                <a
                    className={life ? 'secondary' : 'secondary is-waiting'}
                    href={life ? share(server, life) : undefined}
                    onClick={() => track('Post a server')}
                    target="_blank"
                    rel="noreferrer"
                >
                    Post yours
                </a>
            </div>
        </section>
    )
}
