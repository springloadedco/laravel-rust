type Props = { leaders: [name: string, points: number][]; limit: number; myName: string }

export function Leaderboard({ leaders, limit, myName }: Props) {
    return (
        <ol className="leaders">
            {leaders.slice(0, limit).map(([name, points], index) => (
                <li key={`${index}-${name}`} className={name === myName ? 'is-me' : ''}>
                    <span className="leaders-name">{name}</span>
                    <span className="leaders-points">{points.toLocaleString()}</span>
                </li>
            ))}
            {leaders.length === 0 && <li className="leaders-empty">Nobody has scored yet</li>}
        </ol>
    )
}
