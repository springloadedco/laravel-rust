import { router } from '@inertiajs/react'

import { track } from '../../exhibits/fathom'
import { count, milliseconds } from '../../exhibits/format'
import { Life, Server } from '../types'

type Props = { server: Server; life: Life | null; isLifeMissing: boolean }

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

/** The server's birth certificate: its number, how long it lived, and what the host recorded. */
export function Certificate({ server, life, isLifeMissing }: Props) {
    return (
        <section className="certificate surface-blossom">
            <span className="eyebrow">Certificate of birth and death</span>
            <h1>Server #{count(server.number)}</h1>

            <p className="lived">
                {life ? (
                    <>
                        Lived <strong>{milliseconds(life.exited)} ms</strong>.
                    </>
                ) : (
                    <>
                        Answered you after <strong>{milliseconds(server.asked)} ms</strong>.
                    </>
                )}
                <br />
                Served one person: you.
            </p>

            {life && (
                <dl>
                    <div>
                        <dt>Born</dt>
                        <dd>{bornAt(life)}</dd>
                    </div>
                    <div>
                        <dt>Process</dt>
                        <dd>pid {life.pid}</dd>
                    </div>
                    {life.peakKilobytes !== null && (
                        <div>
                            <dt>Most memory held</dt>
                            <dd>{(life.peakKilobytes / 1024).toFixed(1)} MB</dd>
                        </div>
                    )}
                    <div>
                        <dt>Ended</dt>
                        <dd>{life.exitCode === 0 ? 'Stopped, exit code 0' : 'Stopped by a signal'}</dd>
                    </div>
                    {life.queued > 1000 && (
                        <div>
                            <dt>Waited its turn</dt>
                            <dd>{milliseconds(life.queued)} ms</dd>
                        </div>
                    )}
                </dl>
            )}

            {!life && <p className="note">{isLifeMissing ? 'The host has no record of how it ended.' : 'Asking the host how it ended…'}</p>}

            <div className="actions">
                <button
                    className="primary"
                    onClick={() => {
                        track('Boot another server')
                        router.reload()
                    }}
                >
                    Boot another
                </button>
                {life && (
                    <a className="secondary" href={share(server, life)} onClick={() => track('Post a server')} target="_blank" rel="noreferrer">
                        Post yours
                    </a>
                )}
            </div>
        </section>
    )
}
