import { router } from '@inertiajs/react'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { Certificate } from '../server/components/Certificate'
import { Feed } from '../server/components/Feed'
import { Replay } from '../server/components/Replay'
import { rollIn, rollOut } from '../server/roll'
import { Life, Server } from '../server/types'

type Props = { server: Server | null; failure: string | null }

type Shown = { server: Server; life: Life | null; isLifeMissing: boolean }

function isSame(one: Server, other: Server) {
    return one.number === other.number && one.pid === other.pid
}

/** Ask the host for the rest of this server's life, which the server couldn't see. */
async function lifeOf(server: Server): Promise<Life | null> {
    try {
        const response = await fetch(`/server/life?number=${server.number}&pid=${server.pid}`)

        return await response.json()
    } catch {
        return null
    }
}

/**
 * The server the page shows. Another one booted takes its place only once the host has said how it
 * lived, so the page changes once, in place, and the old lines roll out as the new ones roll in.
 */
function Born({ server }: { server: Server }) {
    const certificate = useRef<HTMLElement>(null)
    const [shown, setShown] = useState<Shown>({ server, life: null, isLifeMissing: false })
    const [isAsking, setIsAsking] = useState(false)
    const isSwapped = useRef(false)

    useEffect(() => {
        let isCurrent = true
        const isNext = !isSame(shown.server, server)

        lifeOf(server).then(async (life) => {
            if (isCurrent && isNext) await rollOut(certificate.current)
            if (!isCurrent) return

            isSwapped.current = isNext
            setShown({ server, life, isLifeMissing: life === null })
        })

        return () => {
            isCurrent = false
        }
        // Only a new server is a reason to ask; `shown` is read to tell a first one from the next.
    }, [server.number, server.pid])

    useLayoutEffect(() => {
        if (!isSwapped.current) return

        isSwapped.current = false
        rollIn(certificate.current)
    }, [shown])

    function boot() {
        setIsAsking(true)
        router.reload({ showProgress: false, onFinish: () => setIsAsking(false) })
    }

    return (
        <div className="server">
            <Certificate
                ref={certificate}
                server={shown.server}
                life={shown.life}
                isLifeMissing={shown.isLifeMissing}
                isBooting={isAsking || !isSame(shown.server, server)}
                onBoot={boot}
            />

            <p className="explain">
                Your visit started a new process running this whole Laravel app. It booted, listened on its own port, rendered
                this page for you, and was stopped. A Laravel Rust server boots in a few milliseconds, cheap enough to start one for every visit.
            </p>

            <Replay key={`${shown.server.number}-${shown.server.pid}`} server={shown.server} life={shown.life} />
            <Feed mine={shown.server.number} />
        </div>
    )
}

export default function ServerPage({ server, failure }: Props) {
    return (
        <ExhibitLayout title="A server just for you · Laravel Rust">
            {server ? (
                <Born server={server} />
            ) : (
                <section className="certificate surface-blossom">
                    <span className="eyebrow">No server this time</span>
                    <h1>A server just for you</h1>
                    <p className="lived">{failure}</p>
                    <div className="actions">
                        <button className="primary" onClick={() => router.reload()}>
                            Try again
                        </button>
                    </div>
                </section>
            )}
        </ExhibitLayout>
    )
}
