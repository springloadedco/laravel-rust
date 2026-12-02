import { Leader } from '../league'

type Props = { leaders: Leader[]; limit: number; myName: string }

/** Everyone's goals, assists and wins across every match they played, kept across deploys. */
export function LeagueTable({ leaders, limit, myName }: Props) {
    if (leaders.length === 0) return <p className="league-empty">Nobody has scored yet. Be the first.</p>

    return (
        <table className="league-table">
            <thead>
                <tr>
                    <th scope="col" aria-label="Place" />
                    <th scope="col">Player</th>
                    <th scope="col">Goals</th>
                    <th scope="col">Assists</th>
                    <th scope="col">Wins</th>
                </tr>
            </thead>
            <tbody>
                {leaders.slice(0, limit).map(([name, goals, assists, wins], index) => (
                    <tr key={`${index}-${name}`} className={name === myName ? 'is-me' : ''}>
                        <td>{index + 1}</td>
                        <td>
                            <span className="league-name">{name}</span>
                        </td>
                        <td>{goals.toLocaleString()}</td>
                        <td>{assists.toLocaleString()}</td>
                        <td>{wins.toLocaleString()}</td>
                    </tr>
                ))}
            </tbody>
        </table>
    )
}
