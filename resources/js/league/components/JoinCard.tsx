import { Link } from '@inertiajs/react'
import { CSSProperties, FormEvent, useState } from 'react'

import { Credit } from '../../game/components/Credit'
import { Stats, TEAMS } from '../league'
import { LeagueStats } from './LeagueStats'

type Props = {
    defaultName: string
    maxLength: number
    isFull: boolean
    isTouch: boolean
    stats: Stats | null
    onJoin: (name: string, team: number | null) => void
}

export function JoinCard({ defaultName, maxLength, isFull, isTouch, stats, onJoin }: Props) {
    const [name, setName] = useState(defaultName)
    const trimmed = name.trim()

    // Enter joins whichever team has fewer people.
    const submit = (event: FormEvent) => {
        event.preventDefault()
        if (trimmed) onJoin(trimmed, null)
    }

    return (
        <section className="card join">
            <header className="card-head surface-slate-gray">
                <p className="eyebrow">Laravel for Rust</p>
                <h1>Crate League</h1>
                <p className="tagline">Car soccer, three a side. PHP against Rust.</p>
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
                </form>
                <div className="teams">
                    {TEAMS.map((team, index) => (
                        <button
                            key={team.name}
                            className="team"
                            style={{ '--team': team.color, '--team-ink': team.ink } as CSSProperties}
                            disabled={!trimmed}
                            onClick={() => onJoin(trimmed, index)}
                        >
                            Play for {team.name}
                            {stats && (
                                <small>
                                    {stats.wins[index].toLocaleString()} {stats.wins[index] === 1 ? 'win' : 'wins'} ·{' '}
                                    {stats.goals[index].toLocaleString()} {stats.goals[index] === 1 ? 'goal' : 'goals'}
                                </small>
                            )}
                        </button>
                    ))}
                </div>
                {isFull && <p className="notice">Every seat is taken right now. Try again in a moment.</p>}

                <ul className="rules">
                    <li className="is-artisan">Point the way to go and your car steers there. Knock the ball into the other goal.</li>
                    <li className="is-points">Yellow pads fill your boost. The big ones in the corners fill it right up.</li>
                    <li className="is-crab">Bots take the empty seats, so every match is three against three.</li>
                </ul>
                <p className="controls-help">
                    {isTouch
                        ? 'Drag anywhere to drive. Hold Boost to go faster.'
                        : 'Drive with WASD or the arrow keys, or hold the mouse button. Hold Space to boost.'}
                </p>

                <LeagueStats stats={stats} />
                <Credit>
                    <Link href="/">More exhibits</Link>
                </Credit>
            </div>
        </section>
    )
}
