import { CSSProperties } from 'react'

import { clock } from '../../game/links'
import { TEAMS } from '../league'

type Props = { score: [number, number]; secondsLeft: number; isOvertime: boolean; myTeam: number | null }

export function Scoreboard({ score, secondsLeft, isOvertime, myTeam }: Props) {
    // The viewer's team shoots toward the right of the screen, so its score goes on the left.
    const order = myTeam === 1 ? [1, 0] : [0, 1]

    return (
        <div className="scoreboard">
            {order.map((index) => ({ ...TEAMS[index], index })).map(({ index, ...team }) => (
                <div
                    key={team.name}
                    className={index === myTeam ? 'scoreboard-team is-mine' : 'scoreboard-team'}
                    style={{ '--team': team.color } as CSSProperties}
                >
                    <span>{team.name}</span>
                    <strong>{score[index]}</strong>
                </div>
            ))}
            <div className="scoreboard-clock">
                {isOvertime && <small>Overtime</small>}
                {clock(secondsLeft)}
            </div>
        </div>
    )
}
