import { FormEvent, useEffect, useRef, useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { track } from '../exhibits/fathom'
import { playerKey, store, stored } from '../game/storage'

// PICO-8's palette, with Laravel red (#ff2d20) in place of its red. Index 0 is the background.
const PALETTE = [
    '#000000', '#1d2b53', '#7e2553', '#008751', '#ab5236', '#5f574f', '#c2c3c7', '#fff1e8',
    '#ff2d20', '#ffa300', '#ffec27', '#00e436', '#29adff', '#83769c', '#ff77a8', '#ffccaa',
]

const BRUSHES = [1, 2, 4, 8]

type Person = { name: string; pixels: number; votedToReset: boolean }

type Stats = {
    people: Person[]
    /** The most pixels of all time, as names and pixels. */
    leaders: [name: string, pixels: number][]
    watching: number
    viewers: number
    resetVotes: number
    resetVotesNeeded: number
    resets: number
    pixelsPlaced: number
    requests: number
    memory: number
}

type Props = { size: number; maxName: number; pixels: string; stats: Stats; renderMicros: number }

const SCALE = 5

export default function Canvas({ size, maxName, pixels, stats: initialStats, renderMicros }: Props) {
    const canvas = useRef<HTMLCanvasElement>(null)
    const nameInput = useRef<HTMLInputElement>(null)
    const painting = useRef(false)
    const hasPainted = useRef(false)
    const last = useRef<{ x: number; y: number } | null>(null)
    const seat = useRef<string | null>(null)
    // The server's canvas as last heard, so a rejected stroke can be put back.
    const known = useRef(pixels.split('').map((c) => parseInt(c, 16)))

    // Whose pixels these are, from the key Crab Tag plays with. Read once: where storage is blocked, each read makes a new one.
    const [key] = useState(playerKey)
    const [name, setName] = useState(() => stored('name') ?? '')
    const [draft, setDraft] = useState(name)
    const [editing, setEditing] = useState(!name)
    const [color, setColor] = useState(8)
    const [brush, setBrush] = useState(2)
    const [stats, setStats] = useState(initialStats)
    const [live, setLive] = useState(false)
    const [limited, setLimited] = useState(false)
    const [voted, setVoted] = useState(false)

    const fill = (x: number, y: number, c: number, b: number) => {
        const context = canvas.current!.getContext('2d')!
        context.fillStyle = PALETTE[c]
        context.fillRect(x, y, b, b)
    }

    const drawAll = (hex: string) => {
        known.current = hex.split('').map((c) => parseInt(c, 16))
        for (let i = 0; i < hex.length; i++) fill(i % size, Math.floor(i / size), known.current[i], 1)
    }

    const restore = (x: number, y: number, b: number) => {
        for (let row = y; row < Math.min(y + b, size); row++)
            for (let col = x; col < Math.min(x + b, size); col++) fill(col, row, known.current[row * size + col], 1)
    }

    useEffect(() => drawAll(pixels), [])

    // The stream reconnects with the new name, so the roster lists whoever joined...
    useEffect(() => {
        const events = new EventSource(name ? `/events?name=${encodeURIComponent(name)}` : '/events')
        events.onopen = () => setLive(true)
        events.onerror = () => setLive(false)
        events.addEventListener('seat', (event) => {
            seat.current = (event as MessageEvent).data
            setVoted(false)
        })
        events.addEventListener('stroke', (event) => {
            const [x, y, c, b] = (event as MessageEvent).data.split(',').map(Number)
            for (let row = y; row < Math.min(y + b, size); row++)
                for (let col = x; col < Math.min(x + b, size); col++) known.current[row * size + col] = c
            fill(x, y, c, b)
        })
        events.addEventListener('canvas', (event) => {
            drawAll((event as MessageEvent).data)
            setVoted(false)
        })
        events.addEventListener('stats', (event) => setStats(JSON.parse((event as MessageEvent).data)))

        return () => events.close()
    }, [name])

    const join = (event: FormEvent) => {
        event.preventDefault()
        const cleaned = draft.trim().slice(0, maxName)
        if (!cleaned) return
        store('name', cleaned)
        setName(cleaned)
        setEditing(false)
    }

    const paint = (event: React.PointerEvent<HTMLCanvasElement>) => {
        const rect = canvas.current!.getBoundingClientRect()
        const x = Math.floor(((event.clientX - rect.left) / rect.width) * size)
        const y = Math.floor(((event.clientY - rect.top) / rect.height) * size)
        if (x < 0 || y < 0 || x >= size || y >= size) return

        // Fill in between pointer events, which skip pixels on a quick drag, a half brush at a time...
        const from = last.current ?? { x, y }
        const steps = Math.ceil(Math.max(Math.abs(x - from.x), Math.abs(y - from.y)) / Math.max(1, brush / 2))
        for (let step = last.current ? 1 : 0; step <= steps; step++) {
            const t = steps ? step / steps : 0
            stroke(Math.round(from.x + (x - from.x) * t), Math.round(from.y + (y - from.y) * t))
        }
        last.current = { x, y }
    }

    const stroke = async (cx: number, cy: number) => {
        // The brush is centered on the pointer...
        const x = Math.max(0, cx - Math.floor((brush - 1) / 2))
        const y = Math.max(0, cy - Math.floor((brush - 1) / 2))

        fill(x, y, color, brush)
        const response = await post('/api/strokes', { x, y, color, brush, name, key })
        if (!response.ok) restore(x, y, brush)
        if (response.status === 429) {
            setLimited(true)
            setTimeout(() => setLimited(false), 1500)
        }
    }

    const vote = async () => {
        if (!seat.current) return
        const reset = !voted
        setVoted(reset)
        const response = await post('/api/votes', { token: seat.current, reset })
        if (!response.ok) setVoted(!reset)
    }

    const joined = !!name && !editing

    return (
        <ExhibitLayout title="Pixel canvas · Laravel Rust">
            <div className="pixel">
                <header>
                    <h1>Pixel canvas</h1>
                    <p className="lede">
                        Everyone on this page shares one canvas. Every pixel goes out to every open browser as it's painted, all from
                        one small Rust process on Laravel Cloud.
                    </p>
                </header>

                <div className="layout">
                    <section>
                        {joined ? (
                            <p className="identity">
                                Drawing as <strong>{name}</strong>{' '}
                                <button className="link" onClick={() => setEditing(true)}>
                                    change
                                </button>
                            </p>
                        ) : (
                            <form className="join" onSubmit={join}>
                                <input
                                    ref={nameInput}
                                    value={draft}
                                    onChange={(event) => setDraft(event.target.value)}
                                    maxLength={maxName}
                                    placeholder="Your name"
                                    aria-label="Your name"
                                    autoFocus
                                />
                                <button type="submit" disabled={!draft.trim()}>
                                    Join to draw
                                </button>
                            </form>
                        )}

                        <div className="board">
                            <canvas
                                ref={canvas}
                                width={size}
                                height={size}
                                className={joined ? '' : 'locked'}
                                style={{ width: size * SCALE, height: size * SCALE }}
                                onPointerDown={(event) => {
                                    if (!joined) return nameInput.current?.focus()
                                    painting.current = true
                                    if (!hasPainted.current) track('Paint on canvas')
                                    hasPainted.current = true
                                    last.current = null
                                    event.currentTarget.setPointerCapture(event.pointerId)
                                    paint(event)
                                }}
                                onPointerMove={(event) => painting.current && paint(event)}
                                onPointerUp={() => (painting.current = false)}
                            />
                            {limited && <div className="limited">Slow down a little</div>}
                        </div>

                        <div className="tools">
                            <div className="palette" role="radiogroup" aria-label="Color">
                                {PALETTE.map((hex, index) => (
                                    <button
                                        key={hex}
                                        role="radio"
                                        aria-checked={index === color}
                                        aria-label={hex}
                                        className={index === color ? 'swatch selected' : 'swatch'}
                                        style={{ background: hex }}
                                        onClick={() => setColor(index)}
                                    />
                                ))}
                            </div>
                            <div className="brushes" role="radiogroup" aria-label="Brush size">
                                {BRUSHES.map((size) => (
                                    <button
                                        key={size}
                                        role="radio"
                                        aria-checked={size === brush}
                                        aria-label={`${size} pixel brush`}
                                        className={size === brush ? 'brush selected' : 'brush'}
                                        onClick={() => setBrush(size)}
                                    >
                                        <span style={{ width: size * 2 + 2, height: size * 2 + 2, background: PALETTE[color] }} />
                                    </button>
                                ))}
                            </div>
                        </div>
                    </section>

                    <aside>
                        <h2>
                            Here now <span className={live ? 'dot live' : 'dot'} />
                        </h2>
                        <ul className="roster">
                            {stats.people.map((person) => (
                                <li key={person.name} className={person.name === name ? 'me' : ''}>
                                    <span className="name">
                                        {person.name}
                                        {person.votedToReset && <span className="voted" title="Voted to reset">↺</span>}
                                    </span>
                                    <span className="count">{person.pixels.toLocaleString()}</span>
                                </li>
                            ))}
                            {stats.people.length === 0 && <li className="empty">Nobody has joined yet</li>}
                        </ul>
                        {stats.watching > 0 && <p className="watching">+ {stats.watching.toLocaleString()} watching</p>}

                        <h2 className="all-time">All time</h2>
                        <ol className="roster leaders">
                            {stats.leaders.map(([leader, pixels], index) => (
                                <li key={`${index}-${leader}`} className={leader === name ? 'me' : ''}>
                                    <span className="rank">{index + 1}</span>
                                    <span className="name">{leader}</span>
                                    <span className="count">{pixels.toLocaleString()}</span>
                                </li>
                            ))}
                            {stats.leaders.length === 0 && <li className="empty">Nobody has painted yet</li>}
                        </ol>

                        <div className="reset">
                            <h2>Reset to the logo</h2>
                            <div className="meter">
                                <span style={{ width: `${Math.min(100, (stats.resetVotes / stats.resetVotesNeeded) * 100)}%` }} />
                            </div>
                            <p>
                                {stats.resetVotes} of {stats.resetVotesNeeded} {stats.resetVotesNeeded === 1 ? 'vote' : 'votes'}.
                                Needs two thirds of the people here.
                            </p>
                            <button onClick={vote} disabled={!joined}>
                                {voted ? 'Take back my vote' : 'Vote to reset'}
                            </button>
                        </div>
                    </aside>
                </div>

                <footer className="stats">
                    <Stat value={stats.viewers.toLocaleString()} label="connected" />
                    <Stat value={stats.pixelsPlaced.toLocaleString()} label="pixels placed" />
                    <Stat value={stats.requests.toLocaleString()} label="requests served" />
                    <Stat value={`${(stats.memory / 1024 / 1024).toFixed(1)} MB`} label="server memory" />
                    <Stat value={`${renderMicros} µs`} label="to build this page" />
                </footer>

                <style>{CSS}</style>
            </div>
        </ExhibitLayout>
    )
}

function post(url: string, body: object) {
    return fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify(body),
    })
}

function Stat({ value, label }: { value: string; label: string }) {
    return (
        <span className="stat">
            <strong>{value}</strong> {label}
        </span>
    )
}

// The page follows the brand's light or dark (app.css). The board and its palette are artwork, in square pixels.
const CSS = `
    .pixel .layout { display: grid; grid-template-columns: minmax(0, 642px) minmax(0, 1fr); gap: 40px 56px; align-items: start; margin-top: clamp(28px, 4vw, 48px); }
    @media (max-width: 900px) { .pixel .layout { grid-template-columns: minmax(0, 1fr); } }

    .pixel .join { display: flex; gap: 8px; margin-bottom: 12px; }
    .pixel .join input { flex: 1; min-width: 0; box-sizing: border-box; height: 46px; padding: 0 18px; border: 1px solid var(--ink); border-radius: 999px;
        background: var(--surface); color: var(--ink); font: inherit; font-size: 16px; font-weight: 500; }
    .pixel .join input::placeholder { color: var(--ink-soft); opacity: 1; }
    .pixel .join input:focus-visible { outline-offset: -2px; }
    .pixel .join button, .pixel .reset button { height: 46px; padding: 0 22px; border: 0; border-radius: 999px; background: var(--button); color: var(--button-ink);
        font-weight: 700; white-space: nowrap; transition: opacity var(--duration-state) ease-out; }
    .pixel .join button:hover, .pixel .reset button:hover { opacity: .85; }
    .pixel .join button:disabled, .pixel .reset button:disabled { opacity: .4; cursor: default; }
    .pixel .identity { margin: 0 0 12px; color: var(--ink-soft); font-size: 15px; line-height: 46px; }
    .pixel .identity strong { color: var(--ink); }
    .pixel .link { padding: 0; border: 0; background: none; color: var(--ink-soft); font-size: 15px; text-decoration: underline; text-underline-offset: 3px; }

    .pixel .board { position: relative; }
    .pixel canvas { display: block; width: 100% !important; height: auto !important; aspect-ratio: 1; image-rendering: pixelated;
        cursor: crosshair; touch-action: none; background: #000; }
    .pixel canvas.locked { cursor: not-allowed; }
    .pixel .limited { position: absolute; left: 50%; top: 12px; translate: -50% 0; padding: 6px 14px; border-radius: 999px;
        background: var(--color-energy); color: var(--color-charcoal); font-size: 14px; font-weight: 700; white-space: nowrap; }

    .pixel .tools { display: flex; flex-wrap: wrap; gap: 14px 24px; align-items: center; margin-top: 16px; }
    .pixel .palette { display: grid; grid-template-columns: repeat(8, 32px); gap: 4px; }
    .pixel .swatch { width: 32px; height: 32px; padding: 0; border: 0; box-shadow: inset 0 0 0 1px var(--rule); }
    .pixel .swatch.selected { outline: 2px solid var(--ink); outline-offset: 2px; }
    .pixel .brushes { display: flex; gap: 6px; }
    .pixel .brush { display: grid; place-items: center; width: 44px; height: 44px; padding: 0; border: 1px solid var(--rule); border-radius: 50%;
        background: transparent; transition: border-color var(--duration-state) ease-out; }
    .pixel .brush:hover { border-color: var(--ink); }
    .pixel .brush.selected { border-color: var(--ink); box-shadow: inset 0 0 0 1px var(--ink); }
    .pixel .brush span { display: block; box-shadow: 0 0 0 1px var(--rule); }

    .pixel aside h2 { display: flex; align-items: center; gap: 8px; margin-bottom: 10px; font-size: 18px; }
    .pixel .roster { max-height: 360px; overflow-y: auto; font-size: 15px; }
    .pixel .roster li { display: flex; justify-content: space-between; gap: 12px; padding: 7px 0; border-bottom: 1px solid var(--rule); }
    .pixel .roster li.me .name { font-weight: 700; background-image: linear-gradient(to top, var(--highlight)); }
    .pixel .roster .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .pixel .roster .voted { margin-left: 6px; color: var(--ink-soft); }
    .pixel .roster .count, .pixel .roster .empty { color: var(--ink-soft); }
    .pixel .all-time { margin-top: 36px; }
    .pixel .leaders { max-height: none; }
    .pixel .leaders .rank { min-width: 2ch; color: var(--ink-soft); font-variant-numeric: tabular-nums; }
    .pixel .leaders .name { margin-right: auto; }
    .pixel .roster .count { font-variant-numeric: tabular-nums; }
    .pixel .watching { margin-top: 8px; color: var(--ink-soft); font-size: 14px; }
    .pixel .reset { margin-top: 36px; }
    .pixel .reset p { margin: 10px 0 14px; color: var(--ink-soft); font-size: 14px; }
    .pixel .meter { height: 8px; background: var(--tint); overflow: hidden; }
    .pixel .meter span { display: block; height: 100%; background: var(--button); transition: width var(--duration-state) ease-out; }

    .pixel .stats { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 24px; margin-top: 40px; padding-top: 16px;
        border-top: 1px solid var(--rule); color: var(--ink-soft); font-size: 14px; }
    .pixel .stat strong { color: var(--ink); font-weight: 700; }
    .pixel .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; background: var(--rule); }
    .pixel .dot.live { background: var(--ink); }
`
