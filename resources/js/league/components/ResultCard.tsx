import { CSSProperties } from 'react'

import { Credit } from '../../game/components/Credit'
import { Result, Stats, TEAMS } from '../league'
import { LeagueStats } from './LeagueStats'
import { LeagueTable } from './LeagueTable'

type Props = {
    result: Result
    stats: Stats | null
    ping: number
    mySeat: number | null
    myName: string
    secondsLeft: number
    onLeave: () => void
}

/** How the match went, who scored, and the league table, until the next match starts. */
export function ResultCard({ result, stats, ping, mySeat, myName, secondsLeft, onLeave }: Props) {
    const { score, winner, seats } = result
    const high = Math.max(score[0], score[1])
    const low = Math.min(score[0], score[1])

    return (
        <section className="card result">
            <header className="card-head surface-slate-gray">
                <p className="eyebrow">Full time</p>
                <h2>{winner === null ? `A draw, ${high}–${low}` : `${TEAMS[winner].name} wins ${high}–${low}`}</h2>
                {winner !== null && mySeat !== null && (
                    <p className="tagline">{mySeat % 2 === winner ? 'That one is yours.' : 'They got you this time.'}</p>
                )}
            </header>

            <div className="card-body">
                <div className="result-columns">
                    {TEAMS.map((team, index) => (
                        <div key={team.name} style={{ '--team': team.color } as CSSProperties}>
                            <h3 className="lineup-team">
                                {team.name} <span>Goals</span>
                            </h3>
                            <ul className="lineup">
                                {seats.map(
                                    (seat, number) =>
                                        number % 2 === index && (
                                            <li key={number} className={number === mySeat ? 'is-me' : ''}>
                                                <span className="leaders-name">
                                                    {seat.name}
                                                    {seat.isBot && <small> bot</small>}
                                                </span>
                                                <span className="leaders-points">{seat.goals}</span>
                                            </li>
                                        ),
                                )}
                            </ul>
                        </div>
                    ))}
                </div>

                <div className="next-row">
                    <p className="next">Next match in {Math.ceil(secondsLeft)}</p>
                    <button className="secondary" onClick={onLeave}>
                        Leave
                    </button>
                </div>

                <h3 className="league-heading">League table</h3>
                <LeagueTable leaders={stats?.leaders ?? []} limit={5} myName={myName} />

                <LeagueStats stats={stats} ping={ping} />
                <Credit />
            </div>
        </section>
    )
}
