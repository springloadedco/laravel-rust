import { Link } from '@inertiajs/react'
import { CSSProperties, FormEvent, useState } from 'react'

import { Credit } from '../../game/components/Credit'
import { Stats, TEAMS } from '../league'
import { LeagueStats } from './LeagueStats'
import { LeagueTable } from './LeagueTable'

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
                <Link href="/" className="eyebrow back">
                    ← All exhibits
                </Link>
                <h1>Crate League</h1>
                <p className="tagline">Car soccer, three a side. PHP against Rust.</p>
                {stats && (
                    <div className="team-tally">
                        <dl>
                            {TEAMS.map((team, index) => (
                                <div key={team.name} className="surface-white" style={{ '--team': team.color } as CSSProperties}>
                                    <dt>{team.name}</dt>
                                    <dd>
                                        <strong>{stats.wins[index].toLocaleString()}</strong> {stats.wins[index] === 1 ? 'win' : 'wins'}
                                    </dd>
                                    <dd>
                                        {stats.goals[index].toLocaleString()} {stats.goals[index] === 1 ? 'goal' : 'goals'}
                                    </dd>
                                </div>
                            ))}
                        </dl>
                        <p>{stats.played.toLocaleString()} {stats.played === 1 ? 'match' : 'matches'} played</p>
                    </div>
                )}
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
                        ? 'Drag anywhere to drive. Hold Boost to go faster. Leave whenever you like.'
                        : 'Drive with WASD or the arrow keys, or hold the mouse button. Hold Space to boost, and press Esc to leave.'}
                </p>

                <h3 className="league-heading">League table</h3>
                <LeagueTable leaders={stats?.leaders ?? []} limit={5} myName={defaultName} />

                <LeagueStats stats={stats} />
                <Credit />
            </div>
        </section>
    )
}
