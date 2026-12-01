import { Head, Link } from '@inertiajs/react'
import { FormEvent, useEffect, useRef, useState } from 'react'

// PICO-8's palette, with Laravel red (#ff2d20) in place of its red. Index 0 is the background.
const PALETTE = [
    '#000000', '#1d2b53', '#7e2553', '#008751', '#ab5236', '#5f574f', '#c2c3c7', '#fff1e8',
    '#ff2d20', '#ffa300', '#ffec27', '#00e436', '#29adff', '#83769c', '#ff77a8', '#ffccaa',
]

const BRUSHES = [1, 2, 4, 8]

const REPOSITORY = 'https://github.com/springloadedco/laravel-rust'

type Person = { name: string; pixels: number; votedToReset: boolean }

type Stats = {
    people: Person[]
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
    const last = useRef<{ x: number; y: number } | null>(null)
    const seat = useRef<string | null>(null)
    // The server's canvas as last heard, so a rejected stroke can be put back.
    const known = useRef(pixels.split('').map((c) => parseInt(c, 16)))

    const [name, setName] = useState(() => localStorage.getItem('name') ?? '')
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
        localStorage.setItem('name', cleaned)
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
        const response = await post('/api/strokes', { x, y, color, brush, name })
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
        <main className="page">
            <Head title="Laravel for Rust" />
            <p className="eyebrow">
                <Link href="/">← All exhibits</Link> · Laravel for Rust
            </p>
            <p className="about">
                Everyone on this page shares one canvas. Every pixel goes out instantly to every open browser,
                all from a single small Rust process on Laravel Cloud. The numbers below are live.{' '}
                Built by <a href="https://springloaded.co">Springloaded</a>. <a href={REPOSITORY}>See the code</a>.
            </p>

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
        </main>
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

// The page follows the brand's light or dark (app.css); the board and its palette are artwork.
const CSS = `
    a { color: inherit; text-underline-offset: 3px; }
    button { font: inherit; }
    .page { max-width: 960px; margin: 0 auto; padding: 40px 20px 56px; }
    .eyebrow { color: var(--ink-soft); font-weight: 700; letter-spacing: .08em; text-transform: uppercase; font-size: 12px; margin: 0 0 8px; }
    .about { color: var(--ink-soft); font-size: 15px; line-height: 1.55; margin: 0 0 24px; max-width: 640px; }
    .layout { display: grid; grid-template-columns: minmax(0, 642px) 1fr; gap: 28px; align-items: start; }
    @media (max-width: 860px) { .layout { grid-template-columns: minmax(0, 1fr); } }

    .join { display: flex; gap: 8px; margin-bottom: 12px; }
    .join input { flex: 1; min-width: 0; background: transparent; border: 1px solid var(--rule); color: var(--ink); border-radius: 999px; padding: 8px 16px; font-size: 15px; }
    .join input::placeholder { color: var(--ink-soft); }
    .join input:focus-visible { outline: 2px solid var(--ink); outline-offset: 1px; }
    .join button, .reset button { background: var(--button); color: var(--button-ink); border: 0; border-radius: 999px; padding: 8px 18px; font-weight: 700; cursor: pointer; }
    .join button:disabled, .reset button:disabled { opacity: .4; cursor: not-allowed; }
    .identity { margin: 0 0 12px; color: var(--ink-soft); font-size: 14px; line-height: 36px; }
    .identity strong { color: var(--ink); }
    .link { background: none; border: 0; color: var(--ink-soft); text-decoration: underline; cursor: pointer; padding: 0; font-size: 14px; }

    .board { position: relative; }
    canvas { display: block; width: 100% !important; height: auto !important; aspect-ratio: 1; image-rendering: pixelated;
        border: 1px solid var(--rule); border-radius: 8px; cursor: crosshair; touch-action: none; background: #000; }
    canvas.locked { cursor: not-allowed; }
    .limited { position: absolute; left: 50%; top: 12px; transform: translateX(-50%); background: var(--energy); color: #231f20;
        padding: 6px 12px; border-radius: 999px; font-size: 13px; font-weight: 700; }

    .tools { display: flex; flex-wrap: wrap; gap: 12px 16px; align-items: center; margin: 14px 0 0; }
    .palette { display: grid; grid-template-columns: repeat(8, 28px); gap: 6px; }
    .swatch { width: 28px; height: 28px; border: 2px solid var(--rule); border-radius: 6px; cursor: pointer; padding: 0; }
    .swatch.selected { border-color: var(--ink); transform: scale(1.12); }
    .brushes { display: flex; gap: 6px; }
    .brush { width: 40px; height: 40px; display: grid; place-items: center; background: transparent; border: 2px solid var(--rule); border-radius: 8px; cursor: pointer; padding: 0; }
    .brush.selected { border-color: var(--ink); }
    .brush span { display: block; border-radius: 2px; outline: 1px solid var(--rule); }

    aside h2 { font-size: 13px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; color: var(--ink-soft); margin: 8px 0 10px; display: flex; align-items: center; gap: 8px; }
    .roster { list-style: none; margin: 0; padding: 0; max-height: 360px; overflow-y: auto; font-size: 14px; }
    .roster li { display: flex; justify-content: space-between; gap: 12px; padding: 5px 0; border-bottom: 1px solid var(--rule); }
    .roster li.me .name { font-weight: 700; background-image: linear-gradient(to top, var(--highlight)); }
    .roster .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .roster .voted { margin-left: 6px; color: var(--ink-soft); }
    .roster .count { color: var(--ink-soft); font-variant-numeric: tabular-nums; }
    .roster .empty { color: var(--ink-soft); }
    .watching { color: var(--ink-soft); font-size: 13px; margin: 8px 0 0; }
    .reset { margin-top: 28px; }
    .reset p { color: var(--ink-soft); font-size: 13px; line-height: 1.5; margin: 8px 0 12px; }
    .meter { height: 6px; background: var(--rule); border-radius: 3px; overflow: hidden; }
    .meter span { display: block; height: 100%; background: var(--button); transition: width .3s; }

    .stats { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 20px; font-size: 13px; color: var(--ink-soft);
        border-top: 1px solid var(--rule); padding-top: 16px; margin-top: 32px; font-variant-numeric: tabular-nums; }
    .stat strong { color: var(--ink); font-weight: 700; }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--rule); display: inline-block; }
    .dot.live { background: #00e436; box-shadow: 0 0 8px #00e436; }
`
