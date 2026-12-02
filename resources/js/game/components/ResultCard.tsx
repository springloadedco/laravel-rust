import { clock } from '../links'
import { Gain, Result, Stats } from '../protocol'
import { Credit } from './Credit'
import { Leaderboard } from './Leaderboard'
import { ServerStats } from './ServerStats'

type Props = {
    result: Result
    gain: Gain | null
    stats: Stats | null
    ping: number
    myName: string
    secondsLeft: number
    onLeave: () => void
}

/** How the round went, what the viewer earned, and who leads, until the next round starts. */
export function ResultCard({ result, gain, stats, ping, myName, secondsLeft, onLeave }: Props) {
    const others = result.survivorCount - result.survivors.length
    const share = new URLSearchParams({
        text: `I'm on ${gain?.points.toLocaleString() ?? 0} points in Crab Tag, a multiplayer game that runs in one Laravel Rust process.`,
        url: `${location.origin}/tag`,
    })

    return (
        <section className="card result">
            <header className="card-head surface-energy">
                <p className="eyebrow">Round over</p>
                <h2>
                    {result.survivorCount === 0
                        ? `The crabs pinched everyone in ${clock(result.seconds)}`
                        : `${result.survivorCount} ${result.survivorCount === 1 ? 'artisan' : 'artisans'} got away`}
                </h2>
                {result.survivorCount > 0 && (
                    <p className="survivors">
                        {result.survivors.join(', ')}
                        {others > 0 && ` and ${others} more`}
                    </p>
                )}
            </header>

            <div className="card-body">
                {gain && (
                    <p className="gain">
                        <strong>+{gain.gained.toLocaleString()}</strong> points
                        <span>
                            {gain.pinches} {gain.pinches === 1 ? 'pinch' : 'pinches'}
                            {gain.survived && ', and you got away'}
                        </span>
                    </p>
                )}

                <div className="result-columns">
                    <div>
                        <h3>Most pinches</h3>
                        <Leaderboard leaders={result.pinchers} limit={5} myName={myName} />
                    </div>
                    <div>
                        <h3>Most points</h3>
                        <Leaderboard leaders={stats?.leaders ?? []} limit={5} myName={myName} />
                    </div>
                </div>

                <div className="next-row">
                    <p className="next">Next round in {Math.ceil(secondsLeft)}</p>
                    <button className="secondary" onClick={onLeave}>
                        Leave
                    </button>
                </div>

                <ServerStats stats={stats} ping={ping} />
                <Credit>
                    <a href={`https://twitter.com/intent/tweet?${share}`} target="_blank" rel="noreferrer">
                        Share your score
                    </a>
                </Credit>
            </div>
        </section>
    )
}
