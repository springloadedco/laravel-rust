import { Stats } from '../league'

/** What the server is doing right now, in a sentence. */
export function LeagueStats({ stats, ping }: { stats: Stats | null; ping?: number }) {
    if (!stats) return null

    const megabytes = (stats.memory / 1024 / 1024).toFixed(0)

    return (
        <p className="server-stats">
            One Rust process runs <strong>{stats.matches.toLocaleString()}</strong> {stats.matches === 1 ? 'match' : 'matches'} right
            now, for {stats.people.toLocaleString()} {stats.people === 1 ? 'person' : 'people'} and {stats.bots.toLocaleString()} bots:{' '}
            <strong>60</strong> updates a second at <strong>{stats.tickMicros.toLocaleString()} µs</strong> each, in{' '}
            <strong>{megabytes} MB</strong> of memory. Your browser runs the same Rust code as WebAssembly, so your car doesn't
            wait for the server.{ping !== undefined && ` Your ping is ${ping} ms.`}
        </p>
    )
}
