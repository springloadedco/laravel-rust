import { Stats } from '../protocol'

/** What the server is doing right now, in a sentence. */
export function ServerStats({ stats, ping }: { stats: Stats | null; ping?: number }) {
    if (!stats) return null

    const players = stats.people + stats.bots
    const megabytes = (stats.memory / 1024 / 1024).toFixed(0)

    return (
        <p className="server-stats">
            One Rust process runs this game: <strong>{players.toLocaleString()}</strong> players (
            {stats.people.toLocaleString()} {stats.people === 1 ? 'person' : 'people'}, {stats.bots} bots),{' '}
            <strong>60</strong> updates a second at <strong>{stats.tickMicros.toLocaleString()} µs</strong> each, in{' '}
            <strong>{megabytes} MB</strong> of memory.{ping !== undefined && ` Your ping is ${ping} ms.`}
        </p>
    )
}
