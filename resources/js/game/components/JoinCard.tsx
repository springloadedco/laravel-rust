import { Link } from '@inertiajs/react'
import { FormEvent, useState } from 'react'

import { Stats } from '../protocol'
import { Credit } from './Credit'
import { ServerStats } from './ServerStats'

type Props = {
    defaultName: string
    maxLength: number
    isFull: boolean
    isTouch: boolean
    stats: Stats | null
    onJoin: (name: string) => void
}

export function JoinCard({ defaultName, maxLength, isFull, isTouch, stats, onJoin }: Props) {
    const [name, setName] = useState(defaultName)

    const submit = (event: FormEvent) => {
        event.preventDefault()
        if (name.trim()) onJoin(name.trim())
    }

    return (
        <section className="card join">
            <header className="card-head surface-energy">
                <Link href="/" className="eyebrow back">
                    ← All exhibits
                </Link>
                <h1>Crab Tag</h1>
                <p className="tagline">The crabs are loose. Don't get pinched.</p>
            </header>

            <div className="card-body">
                <form onSubmit={submit}>
                    <input
                        value={name}
                        onChange={(event) => setName(event.target.value)}
                        maxLength={maxLength}
                        placeholder="Your name"
                        aria-label="Your name"
                        autoComplete="nickname"
                        autoCapitalize="words"
                        enterKeyHint="go"
                        autoFocus={!isTouch}
                    />
                    <button type="submit" className="primary" disabled={!name.trim()}>
                        Play
                    </button>
                </form>
                {isFull && <p className="notice">The arena is full right now. Try again in a moment.</p>}

                <ul className="rules">
                    <li className="is-artisan">You start as an artisan. Keep away from the crabs.</li>
                    <li className="is-crab">A crab that touches you makes you a crab. Then you do the pinching.</li>
                    <li className="is-points">Every second as an artisan and every pinch scores.</li>
                </ul>
                <p className="controls-help">
                    {isTouch
                        ? 'Drag anywhere to move. Tap Dash for a burst of speed. Leave whenever you like.'
                        : 'Move with WASD or the arrow keys, or hold the mouse button. Space dashes, and Esc leaves.'}
                </p>

                <ServerStats stats={stats} />
                <Credit />
            </div>
        </section>
    )
}
