import { router } from '@inertiajs/react'
import { useEffect, useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { Certificate } from '../server/components/Certificate'
import { Feed } from '../server/components/Feed'
import { Replay } from '../server/components/Replay'
import { Life, Server } from '../server/types'

type Props = { server: Server | null; failure: string | null }

/** Ask the host for the rest of this server's life, which the server couldn't see. */
function useLife(server: Server) {
    const [life, setLife] = useState<Life | null>(null)
    const [isMissing, setIsMissing] = useState(false)

    useEffect(() => {
        let isCurrent = true

        fetch(`/server/life?number=${server.number}&pid=${server.pid}`)
            .then((response) => response.json())
            .then((found: Life | null) => {
                if (!isCurrent) return
                setLife(found)
                setIsMissing(found === null)
            })
            .catch(() => isCurrent && setIsMissing(true))

        return () => {
            isCurrent = false
        }
    }, [server.number, server.pid])

    return { life, isMissing }
}

function Born({ server }: { server: Server }) {
    const { life, isMissing } = useLife(server)

    return (
        <div className="server">
            <Certificate server={server} life={life} isLifeMissing={isMissing} />

            <p className="explain">
                Your visit started a new process running this whole Laravel app. It booted, listened on its own port, rendered
                this page for you, and was stopped. In Rust a whole server boots in a few milliseconds, cheap enough to start one for every visit.
            </p>

            {life && <Replay server={server} life={life} />}
            <Feed mine={server.number} />
        </div>
    )
}

export default function ServerPage({ server, failure }: Props) {
    return (
        <ExhibitLayout title="A server just for you · Laravel Rust">
            {server ? (
                <Born key={`${server.number}-${server.pid}`} server={server} />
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
