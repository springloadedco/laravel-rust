import { clock } from '../links'

type Props = { crabs: number; artisans: number; secondsLeft: number; isRunning: boolean }

/** Both sides' numbers, with the time left in the round or until the next one. */
export function RoundBar({ crabs, artisans, secondsLeft, isRunning }: Props) {
    const total = Math.max(crabs + artisans, 1)

    return (
        <div className="round-bar">
            <div className="round-sides">
                <span className="round-side is-crabs" aria-label={`${crabs} crabs`}>
                    {crabs}
                </span>
                <div className="round-meter">
                    <span style={{ width: `${(crabs / total) * 100}%` }} />
                </div>
                <span className="round-side is-artisans" aria-label={`${artisans} artisans`}>
                    {artisans}
                </span>
            </div>
            <div className="round-time">{isRunning ? clock(secondsLeft) : `Next round in ${Math.ceil(secondsLeft)}`}</div>
        </div>
    )
}
