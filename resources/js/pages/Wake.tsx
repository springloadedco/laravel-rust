import { useEffect, useRef, useState } from 'react'

import css from '../../css/wake.css?inline'
import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { track } from '../exhibits/fathom'
import { count } from '../exhibits/format'
import { useEventStream } from '../exhibits/useEventStream'
import { REPOSITORY } from '../game/links'
import { History, Spread } from '../wake/Charts'

/** One box's part in a race. Times are microseconds, until its whole reply was back. */
type Lap = { name: string; asleep: number | null; awake: number | null }
type Race = { number: number; at: number; laps: Lap[]; counted: boolean }
type Median = { name: string; asleep: number | null; awake: number | null; wakes: number }
/** Each box's wakes from every counted race, in milliseconds, oldest first. */
type State = { races: number; asleepAt: number; running: Race | null; recent: Race[]; medians: Median[]; samples: Record<string, number[]> }

type Turnstile = { render: (element: HTMLElement, options: object) => string; remove: (id: string) => void }
declare global {
    interface Window {
        turnstile?: Turnstile
    }
}

/** Cloudflare's Turnstile script, loaded once, the first time a visitor needs it. */
let loading: Promise<Turnstile> | null = null
function loadTurnstile() {
    loading ??= new Promise((resolve, reject) => {
        const script = document.createElement('script')
        script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit'
        script.async = true
        script.onload = () => (window.turnstile ? resolve(window.turnstile) : reject())
        script.onerror = () => {
            loading = null
            reject()
        }
        document.head.append(script)
    })

    return loading
}

const BOXES = [
    { name: 'rust', title: 'Laravel Rust', short: 'Rust', runs: 'Its own server, one process' },
    { name: 'php', title: 'Laravel PHP', short: 'PHP-FPM', runs: 'PHP-FPM, Laravel Cloud’s default' },
    { name: 'octane', title: 'Laravel PHP + Octane', short: 'Octane', runs: 'Octane, workers that stay booted' },
]

/** A bar that reaches this many milliseconds fills its lane, unless a box took longer. */
const FULL_LANE = 1000

/**
 * Measured on Laravel Cloud on 5 December 2026, on copies of the same three apps, each alone on a
 * Flex box with 1 vCPU and 512 MiB in US East that never slept. Memory is the whole container's,
 * from its cgroup. Requests a second are the most answered with a 200, over 30 seconds at 64, 256
 * and 1,024 connections at once, from a load generator outside Cloud (`oha`). Rust's JSON number
 * was still climbing at 1,024 connections, which is as far as the generator went.
 */
const MEASURED = [
    { label: 'Memory, idle', rust: '17 MB', php: '47 MB', octane: '133 MB' },
    { label: 'Memory, busiest', rust: '76 MB', php: '143 MB', octane: '225 MB' },
    { label: 'Requests a second, JSON', rust: '6,907+', php: '208', octane: '816' },
    { label: 'Requests a second, primes', rust: '934', php: '122', octane: '210' },
]

function ms(micros: number) {
    return Math.round(micros / 1000)
}

/** This page's clock, moved to the server's, ticking while `isTicking`. */
function useNow(offset: number, isTicking: boolean) {
    const [now, setNow] = useState(() => Date.now() + offset)

    useEffect(() => {
        setNow(Date.now() + offset)
        if (!isTicking) return

        let frame = 0
        const tick = () => {
            setNow(Date.now() + offset)
            frame = requestAnimationFrame(tick)
        }
        frame = requestAnimationFrame(tick)

        return () => cancelAnimationFrame(frame)
    }, [offset, isTicking])

    return now
}

function countdown(millis: number) {
    const seconds = Math.ceil(millis / 1000)

    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
}

/** The lanes, the button, and the race as it happens. */
type Gate = { free: boolean; siteKey: string | null }

function Track({ state, offset, gate }: { state: State; offset: number; gate: Gate }) {
    const [isAsking, setIsAsking] = useState(false)
    // After a visitor's free race: whether to show Turnstile, and whether they've used up the hour with none to show.
    const [needsCheck, setNeedsCheck] = useState(!gate.free && gate.siteKey !== null)
    const [isSpent, setIsSpent] = useState(!gate.free && gate.siteKey === null)
    const [token, setToken] = useState<string | null>(null)
    // A new widget for each race, since a token is good for one.
    const [round, setRound] = useState(0)
    const widget = useRef<HTMLDivElement>(null)
    // When this page saw the running race start, by its own clock, so its lanes count up from zero.
    const seen = useRef<{ number: number; at: number } | null>(null)
    const running = state.running
    if (running && seen.current?.number !== running.number) seen.current = { number: running.number, at: Date.now() + offset }

    const latest = running ?? state.recent[0] ?? null
    const now = useNow(offset, running !== null || Date.now() + offset < state.asleepAt)
    const isSleeping = !running && now >= state.asleepAt

    // Turnstile, once this visitor has had their free race, and again after each race it allowed...
    useEffect(() => {
        if (!needsCheck || !gate.siteKey || !widget.current) return
        let id: string | null = null
        let isCurrent = true
        loadTurnstile().then((turnstile) => {
            if (!isCurrent || !widget.current) return
            id = turnstile.render(widget.current, {
                sitekey: gate.siteKey,
                action: 'wake',
                callback: (said: string) => setToken(said),
                'expired-callback': () => setToken(null),
            })
        })

        return () => {
            isCurrent = false
            if (id) window.turnstile?.remove(id)
        }
    }, [needsCheck, round, gate.siteKey])

    async function wake() {
        setIsAsking(true)
        track('Start a wake race')
        try {
            const response = await fetch('/api/wake/races', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
                body: JSON.stringify({ token }),
            })
            setToken(null)
            setRound((round) => round + 1)
            if (response.status === 202 || response.status === 428) setNeedsCheck(gate.siteKey !== null)
            if (response.status === 202 && gate.siteKey === null) setIsSpent(true)
            if (response.status === 429) setIsSpent(true)
        } finally {
            setIsAsking(false)
        }
    }

    const isBlocked = isSpent || (needsCheck && !token)

    const elapsed = running && seen.current ? Math.max(0, now - seen.current.at) : 0
    const lanes = BOXES.map((box) => {
        const lap = latest?.laps.find((lap) => lap.name === box.name)
        const millis = lap?.asleep != null ? ms(lap.asleep) : running ? elapsed : null

        return { ...box, lap, millis }
    })
    const longest = Math.max(FULL_LANE, ...lanes.map((lane) => lane.millis ?? 0))
    const first = latest?.laps.filter((lap) => lap.asleep !== null).sort((one, other) => one.asleep! - other.asleep!)[0]?.name

    return (
        <section className="race surface-energy">
            <ol className="lanes">
                {lanes.map((lane) => {
                    const isFirst = lane.name === first
                    const isDone = lane.lap !== undefined
                    const status = running
                        ? isDone
                            ? lane.lap!.asleep === null
                                ? 'No answer'
                                : `Awake${isFirst ? ', first' : ''}`
                            : 'Waking…'
                        : isSleeping
                          ? 'Asleep'
                          : lane.lap?.asleep === null
                            ? 'No answer'
                            : 'Awake'

                    return (
                        <li key={lane.name} className={isFirst ? 'is-first' : undefined}>
                            <span className="lane-name">
                                <strong>{lane.title}</strong>
                                <span>{lane.runs}</span>
                            </span>
                            <span className="lane-bar" aria-hidden="true">
                                <i style={{ width: `${((lane.millis ?? 0) / longest) * 100}%` }} className={isDone ? 'is-done' : undefined} />
                            </span>
                            <span className="lane-time">
                                <strong>{lane.millis === null ? '—' : `${count(lane.millis)} ms`}</strong>
                                <span className={isSleeping ? 'is-asleep' : undefined}>{status}</span>
                            </span>
                        </li>
                    )
                })}
            </ol>

            <div className="race-foot">
                <button className="primary" onClick={wake} disabled={!isSleeping || isAsking || isBlocked} aria-busy={isAsking || running !== null}>
                    {running ? 'Waking them…' : 'Wake them all'}
                </button>
                <p className="note" aria-live="polite">
                    {running
                        ? 'This server asked all three at the same moment. Each time is until its whole reply was back.'
                        : isSleeping
                          ? isSpent
                              ? 'All three are asleep. You’ve had your race this hour, so someone else can wake them.'
                              : needsCheck && !token
                                ? 'All three are asleep. You’ve had a race, so show you’re a person first.'
                                : 'All three are asleep. One press wakes them for everyone watching.'
                          : `They fall asleep again in ${countdown(state.asleepAt - now)}. Then anyone can wake them.`}
                </p>
                {needsCheck && !isSpent && <div className="turnstile" ref={widget} />}
            </div>
        </section>
    )
}

/** Every counted race's wakes, as a spread and as they came in. */
function Charts({ state }: { state: State }) {
    const series = BOXES.map((box) => ({ name: box.name, title: box.title, samples: state.samples[box.name] ?? [] }))
    if (series.every((one) => one.samples.length === 0)) return null

    return (
        <section className="charts">
            <h2>Every race so far</h2>
            <Spread series={series} />
            <History series={series} />
        </section>
    )
}

/** The medians over every counted race, and what the same boxes did under load. */
function Results({ state }: { state: State }) {
    const wakes = Math.min(...state.medians.map((median) => median.wakes))

    return (
        <section className="results">
            <h2>{wakes === 0 ? 'No counted races yet' : `Over ${count(wakes)} ${wakes === 1 ? 'race' : 'races'}`}</h2>
            <p className="note">
                Asleep and awake are medians of the races, timed from this server in the same region. Awake is the same request again,
                straight after. The rest was measured once, on copies of the same apps that stayed awake under load for 30 seconds at a time.
                Primes counts the primes below 20,000 on every request, the same loop in both.
            </p>

            <table>
                <thead>
                    <tr>
                        <th />
                        {BOXES.map((box) => (
                            <th key={box.name}>{box.short}</th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    <tr>
                        <th>Asleep</th>
                        {BOXES.map((box) => {
                            const median = state.medians.find((median) => median.name === box.name)
                            return <td key={box.name}>{median?.asleep != null ? `${count(ms(median.asleep))} ms` : '—'}</td>
                        })}
                    </tr>
                    <tr>
                        <th>Awake</th>
                        {BOXES.map((box) => {
                            const median = state.medians.find((median) => median.name === box.name)
                            return <td key={box.name}>{median?.awake != null ? `${count(ms(median.awake))} ms` : '—'}</td>
                        })}
                    </tr>
                    {MEASURED.map((row) => (
                        <tr key={row.label}>
                            <th>{row.label}</th>
                            <td>{row.rust}</td>
                            <td>{row.php}</td>
                            <td>{row.octane}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </section>
    )
}

function Recent({ state }: { state: State }) {
    const races = state.recent.filter((race) => race.number !== state.running?.number)

    return (
        <section className="recent">
            <h2>Latest races</h2>
            {races.length === 0 ? (
                <p className="note">None yet. Yours will be the first.</p>
            ) : (
                <ol>
                    {races.map((race) => (
                        <li key={race.number}>
                            <span className="recent-number">#{count(race.number)}</span>
                            <span className="recent-laps">
                                {BOXES.map((box) => {
                                    const lap = race.laps.find((lap) => lap.name === box.name)
                                    return (
                                        <span key={box.name}>
                                            {box.short} <strong>{lap?.asleep != null ? `${count(ms(lap.asleep))} ms` : '—'}</strong>
                                        </span>
                                    )
                                })}
                            </span>
                            {!race.counted && <span className="recent-uncounted">not counted: one was already awake</span>}
                        </li>
                    ))}
                </ol>
            )}
        </section>
    )
}

export default function WakePage({ state: first, now, free, siteKey }: { state: State; now: number } & Gate) {
    const [state, setState] = useState(first)
    // How far the server's clock is ahead of this page's.
    const [offset] = useState(() => now - Date.now())

    useEventStream<{ state: State }>('/wake/events', { state: setState })

    return (
        <ExhibitLayout title="Wake race · Laravel Rust">
            <style>{css}</style>
            <header>
                <span className="eyebrow">Scale to zero</span>
                <h1>Wake race</h1>
                <p className="lede">
                    Three more Laravel apps live on Laravel Cloud next to this one, each on the smallest box it sells: 1 vCPU and 512 MB, about
                    $6 a month while it’s awake. They sleep after a minute without a visit, and asleep they cost nothing. Wake them all at once.
                </p>
            </header>

            <Track state={state} offset={offset} gate={{ free, siteKey }} />
            <Charts state={state} />
            <Results state={state} />
            <Recent state={state} />

            <p className="explain">
                The apps answer the same three routes, with no database: <a href={`${REPOSITORY}/tree/main/bench/rust`}>Laravel Rust</a> and{' '}
                <a href={`${REPOSITORY}/tree/main/bench/php`}>Laravel PHP</a>, which runs twice, on PHP-FPM and on Octane. Each race asks every
                app for its front page from this server. A race where an app answered in about its awake time, because something else had just
                woken it, isn’t counted. Each time is a whole request: Laravel Cloud holding it while the app wakes, the app answering, and the
                way back. Laravel’s own benchmark times only the platform restoring the app, from inside Cloud, so its wake times are shorter
                than these, and the gap between Rust and PHP is a larger share of them.
            </p>
        </ExhibitLayout>
    )
}
