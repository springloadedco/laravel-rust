import { count } from '../exhibits/format'

export type Series = { name: string; title: string; samples: number[] }

/** The value at a percentile, by linear interpolation at (n - 1) × p / 100, as Laravel's benchmark computes them. */
export function percentile(sorted: number[], p: number) {
    if (sorted.length === 0) return 0
    const at = ((sorted.length - 1) * p) / 100
    const below = Math.floor(at)
    const above = Math.min(sorted.length - 1, below + 1)

    return sorted[below] + (sorted[above] - sorted[below]) * (at - below)
}

/** A round top for an axis that reaches `value`, and the step between its lines. */
function axis(value: number) {
    const step = value > 1200 ? 500 : value > 600 ? 200 : 100

    return { top: Math.max(step * 2, Math.ceil(value / step) * step), step }
}

function lines(top: number, step: number) {
    return Array.from({ length: top / step + 1 }, (_, index) => index * step)
}

function label(ms: number) {
    return ms >= 1000 && ms % 1000 === 0 ? `${ms / 1000}s` : `${ms}ms`
}

/** One row per app, as the benchmark's chart has them: the median, the 5th and 95th percentiles, and the 1st to the 99th. */
export function Spread({ series }: { series: Series[] }) {
    const rows = series.map((one) => {
        const sorted = [...one.samples].sort((a, b) => a - b)
        const at = (p: number) => percentile(sorted, p)

        return { ...one, p1: at(1), p5: at(5), p50: at(50), p95: at(95), p99: at(99) }
    })
    const { top, step } = axis(Math.max(...rows.map((row) => row.p99)))
    const x = (ms: number) => `${(ms / top) * 100}%`

    return (
        <figure className="spread">
            <figcaption className="note">Dot: median. Line: percentiles 1 to 99. Ticks: 5th and 95th percentiles.</figcaption>
            <div className="spread-rows">
                {rows.map((row) => (
                    <div key={row.name} className={`spread-row is-${row.name}`}>
                        <span className="spread-name">{row.title}</span>
                        <span className="spread-median">{row.samples.length ? `${count(Math.round(row.p50))} ms` : '—'}</span>
                        <span className="spread-track">
                            {row.samples.length > 0 && (
                                <>
                                    <i className="spread-line" style={{ left: x(row.p1), width: x(row.p99 - row.p1) }} />
                                    <i className="spread-tick" style={{ left: x(row.p5) }} />
                                    <i className="spread-tick" style={{ left: x(row.p95) }} />
                                    <i className="spread-dot" style={{ left: x(row.p50) }} />
                                </>
                            )}
                        </span>
                    </div>
                ))}
                <div className="spread-row spread-axis" aria-hidden="true">
                    <span className="spread-track">
                        {lines(top, step).map((ms) => (
                            <span key={ms} style={{ left: x(ms) }}>
                                {label(ms)}
                            </span>
                        ))}
                    </span>
                </div>
            </div>
        </figure>
    )
}

/** Every counted race left to right, each app's wake as a point, and the median of all its wakes so far as a line. */
export function History({ series }: { series: Series[] }) {
    const races = Math.max(...series.map((one) => one.samples.length))
    const { top, step } = axis(Math.max(...series.flatMap((one) => one.samples)))
    // A race's x, in a box 1,000 wide, and a time's y, in a box 1,000 tall...
    const x = (index: number) => (races <= 1 ? 500 : (index / (races - 1)) * 1000)
    const y = (ms: number) => 1000 - (Math.min(ms, top) / top) * 1000

    const medians = (samples: number[]) => {
        const sorted: number[] = []
        return samples.map((sample) => {
            const at = sorted.findIndex((one) => one > sample)
            sorted.splice(at === -1 ? sorted.length : at, 0, sample)
            return percentile(sorted, 50)
        })
    }

    return (
        <figure className="history">
            <figcaption className="note">
                Each point is one app’s wake in one race, oldest on the left. Each line is the median of that app’s wakes up to that race.
            </figcaption>
            <div className="history-plot">
                <span className="history-axis" aria-hidden="true">
                    {lines(top, step).map((ms) => (
                        <span key={ms} style={{ top: `${(y(ms) / 1000) * 100}%` }}>
                            {label(ms)}
                        </span>
                    ))}
                </span>
                <svg viewBox="0 0 1000 1000" preserveAspectRatio="none" role="img" aria-label={`Wakes over ${count(races)} races`}>
                    {lines(top, step).map((ms) => (
                        <line key={ms} className="history-grid" x1={0} x2={1000} y1={y(ms)} y2={y(ms)} />
                    ))}
                    {series.map((one) => (
                        <g key={one.name} className={`history-series is-${one.name}`}>
                            {one.samples.map((sample, index) => (
                                <line key={index} className="history-point" x1={x(index)} x2={x(index)} y1={y(sample)} y2={y(sample)} />
                            ))}
                            <polyline className="history-median" points={medians(one.samples).map((ms, index) => `${x(index)},${y(ms)}`).join(' ')} />
                        </g>
                    ))}
                </svg>
            </div>
            <ul className="history-key">
                {series.map((one) => (
                    <li key={one.name} className={`is-${one.name}`}>
                        <i />
                        {one.title}
                    </li>
                ))}
                <li className="history-races">
                    {count(races)} {races === 1 ? 'race' : 'races'}
                </li>
            </ul>
        </figure>
    )
}
