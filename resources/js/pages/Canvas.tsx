import { FormEvent, useEffect, useRef, useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { track } from '../exhibits/fathom'
import { count, milliseconds } from '../exhibits/format'
import { playerKey, store, stored } from '../game/storage'

// PICO-8's palette, with Laravel red (#ff2d20) in place of its red. Index 0 is the background.
const PALETTE = [
    '#000000', '#1d2b53', '#7e2553', '#008751', '#ab5236', '#5f574f', '#c2c3c7', '#fff1e8',
    '#ff2d20', '#ffa300', '#ffec27', '#00e436', '#29adff', '#83769c', '#ff77a8', '#ffccaa',
]

/** Each colour as the four bytes of one pixel of ImageData, read as a little-endian word. */
const WORDS = PALETTE.map((hex) => {
    const rgb = parseInt(hex.slice(1), 16)
    return ((0xff << 24) | ((rgb & 0xff) << 16) | (rgb & 0xff00) | (rgb >> 16)) >>> 0
})

const BRUSHES = [1, 2, 4, 8, 16]

/** The closest the view zooms in, in screen pixels for each pixel of the canvas. */
const MAX_ZOOM = 40

/** How long a finger waits before it paints, in case a second one is coming to pinch. */
const TOUCH_WAIT = 90

/** How often a drag sends the path it has painted since, at most. */
const SEND_EVERY = 50

type Person = { name: string; pixels: number; votedToReset: boolean }

/** A territory as the server ranks it: its colour, its size, its first pixel, and who painted most of it. */
type Territory = [color: number, size: number, x: number, y: number, painter: string]

type Territories = { pixels: number; regions: number; micros: number; top: Territory[] }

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
    /** The last time the server mapped the canvas, or null before its first. */
    territories: Territories | null
    memory: number
}

type Props = {
    size: number
    maxName: number
    maxBrush: number
    maxReach: number
    maxPoints: number
    /** How many times as long the same labelling took in PHP 8.4, with its JIT and without. */
    php: { jit: number; noJit: number }
    pixels: string
    stats: Stats
    renderMicros: number
}

type Point = { x: number; y: number }

/** A row a stroke covers: the row, and its first and past-last column. */
type Row = [row: number, left: number, right: number]

/** The server's canvas as last heard: every pixel's colour, and whether anyone painted it. */
type Known = { colors: Uint8Array; painted: Uint8Array }

/** A territory's outline, as x1, y1, x2, y2 of each edge in canvas pixels, and where its number goes. */
type Outline = { rank: number; x: number; y: number; edges: number[] }

type Gesture =
    | { kind: 'paint'; last: Point; path: Point[]; rows: Row[]; sentAt: number; timer: number }
    | { kind: 'waiting'; at: Point; timer: number }
    | { kind: 'pan'; last: Point }
    | { kind: 'pinch'; distance: number; middle: Point }

export default function Canvas({ size, maxName, maxBrush, maxReach, maxPoints, php, pixels, stats: initialStats, renderMicros }: Props) {
    const viewport = useRef<HTMLDivElement>(null)
    const board = useRef<HTMLCanvasElement>(null)
    const overlay = useRef<HTMLCanvasElement>(null)
    const nameInput = useRef<HTMLInputElement>(null)
    const hasPainted = useRef(false)
    const seat = useRef<string | null>(null)
    const known = useRef<Known | null>(null)
    const image = useRef<{ data: ImageData; words: Uint32Array } | null>(null)
    // What the screen shows: the canvas scaled by `scale` and moved by x, y, in a square `width` across.
    const view = useRef({ scale: 1, x: 0, y: 0, width: 0 })
    const outlines = useRef<Outline[]>([])
    const marks = useRef(new Int32Array(size * size))
    const pointers = useRef(new Map<number, Point>())
    const gesture = useRef<Gesture | null>(null)
    const hovering = useRef(false)

    // Whose pixels these are, from the key Crab Tag plays with. Read once: where storage is blocked, each read makes a new one.
    const [key] = useState(playerKey)
    const [name, setName] = useState(() => stored('name') ?? '')
    const [draft, setDraft] = useState(name)
    const [editing, setEditing] = useState(!name)
    const [color, setColor] = useState(8)
    const [brush, setBrush] = useState(4)
    const [mode, setMode] = useState<'paint' | 'move'>('paint')
    const [spaceHeld, setSpaceHeld] = useState(false)
    const [moving, setMoving] = useState(false)
    const [stats, setStats] = useState(initialStats)
    const [live, setLive] = useState(false)
    const [limited, setLimited] = useState(false)
    const [voted, setVoted] = useState(false)

    const joined = !!name && !editing

    // Drawing the canvas...

    const put = (left: number, top: number, right: number, bottom: number) =>
        board.current?.getContext('2d')!.putImageData(image.current!.data, 0, 0, left, top, right - left, bottom - top)

    /** Shows rows in one colour, or as the server last had them when `color` is null. */
    const show = (rows: Row[], color: number | null) => {
        if (!rows.length) return
        const { words } = image.current!
        const { colors } = known.current!
        let [left, right] = [size, 0]
        for (const [row, from, to] of rows) {
            for (let i = row * size + from; i < row * size + to; i++) words[i] = WORDS[color ?? colors[i]]
            left = Math.min(left, from)
            right = Math.max(right, to)
        }
        put(left, rows[0][0], right, rows[rows.length - 1][0] + 1)
    }

    const load = (runs: string) => {
        known.current = decode(runs, size)
        const data = image.current?.data ?? new ImageData(size, size)
        const words = new Uint32Array(data.data.buffer)
        const { colors } = known.current
        for (let i = 0; i < words.length; i++) words[i] = WORDS[colors[i]]
        image.current = { data, words }
        put(0, 0, size, size)
    }

    // Moving the view...

    const fit = () => view.current.width / size

    const drawOutlines = () => {
        const element = overlay.current
        const v = view.current
        if (!element || !v.width) return
        const context = element.getContext('2d')!
        const ratio = element.width / v.width
        context.setTransform(1, 0, 0, 1, 0, 0)
        context.clearRect(0, 0, element.width, element.height)
        context.setTransform(ratio, 0, 0, ratio, 0, 0)

        context.beginPath()
        for (const { edges } of outlines.current) {
            for (let k = 0; k < edges.length; k += 4) {
                context.moveTo(v.x + edges[k] * v.scale, v.y + edges[k + 1] * v.scale)
                context.lineTo(v.x + edges[k + 2] * v.scale, v.y + edges[k + 3] * v.scale)
            }
        }
        context.lineCap = 'square'
        context.strokeStyle = 'rgba(0, 0, 0, 0.85)'
        context.lineWidth = 3.5
        context.stroke()
        context.strokeStyle = '#fff'
        context.lineWidth = 1.5
        context.stroke()

        context.font = '700 11px Satoshi, system-ui, sans-serif'
        context.textAlign = 'center'
        context.textBaseline = 'middle'
        for (const { rank, x, y } of outlines.current) {
            const [cx, cy] = [v.x + (x + 0.5) * v.scale, v.y + (y + 0.5) * v.scale]
            context.beginPath()
            context.arc(cx, cy, 9, 0, Math.PI * 2)
            context.fillStyle = '#fff'
            context.fill()
            context.lineWidth = 1.5
            context.strokeStyle = '#000'
            context.stroke()
            context.fillStyle = '#000'
            context.fillText(String(rank), cx, cy + 0.5)
        }
    }

    /** Keeps the canvas filling the square, then moves it there and redraws the outlines. */
    const place = () => {
        const v = view.current
        v.scale = Math.min(Math.max(v.scale, fit()), MAX_ZOOM)
        v.x = Math.min(0, Math.max(v.width - size * v.scale, v.x))
        v.y = Math.min(0, Math.max(v.width - size * v.scale, v.y))
        if (board.current) board.current.style.transform = `translate(${v.x}px, ${v.y}px) scale(${v.scale})`
        drawOutlines()
    }

    /** Zooms by `factor`, keeping the canvas pixel under the screen point `at` where it is. */
    const zoom = (factor: number, at: Point = { x: view.current.width / 2, y: view.current.width / 2 }) => {
        const v = view.current
        const scale = Math.min(Math.max(v.scale * factor, fit()), MAX_ZOOM)
        v.x = at.x - ((at.x - v.x) * scale) / v.scale
        v.y = at.y - ((at.y - v.y) * scale) / v.scale
        v.scale = scale
        place()
    }

    const pan = (dx: number, dy: number) => {
        view.current.x += dx
        view.current.y += dy
        place()
    }

    /** Zooms in on a territory, with its first pixel in the middle. */
    const visit = (x: number, y: number) => {
        const v = view.current
        v.scale = Math.max(v.scale, fit() * 4)
        v.x = v.width / 2 - (x + 0.5) * v.scale
        v.y = v.width / 2 - (y + 0.5) * v.scale
        place()
    }

    useEffect(() => {
        load(pixels)
        const element = viewport.current!
        const observer = new ResizeObserver(() => {
            const width = element.clientWidth
            const v = view.current
            if (!width) return
            if (v.width) {
                const ratio = width / v.width
                v.x *= ratio
                v.y *= ratio
                v.scale *= ratio
            } else {
                v.scale = width / size
            }
            v.width = width
            overlay.current!.width = overlay.current!.height = Math.round(width * devicePixelRatio)
            place()
        })
        observer.observe(element)

        // The wheel zooms, as a map's does. A trackpad's pinch comes as a wheel with ctrl held...
        const wheel = (event: WheelEvent) => {
            event.preventDefault()
            const rect = element.getBoundingClientRect()
            const delta = event.deltaY * (event.deltaMode === 1 ? 16 : 1)
            zoom(Math.exp(-delta * (event.ctrlKey ? 0.01 : 0.002)), { x: event.clientX - rect.left, y: event.clientY - rect.top })
        }
        element.addEventListener('wheel', wheel, { passive: false })

        // Holding space over the canvas moves it, as in drawing apps...
        const typing = (event: KeyboardEvent) => event.target instanceof HTMLInputElement
        const down = (event: KeyboardEvent) => {
            if (event.code !== 'Space' || typing(event) || !hovering.current) return
            event.preventDefault()
            setSpaceHeld(true)
        }
        const up = (event: KeyboardEvent) => event.code === 'Space' && setSpaceHeld(false)
        addEventListener('keydown', down)
        addEventListener('keyup', up)

        return () => {
            observer.disconnect()
            element.removeEventListener('wheel', wheel)
            removeEventListener('keydown', down)
            removeEventListener('keyup', up)
        }
    }, [])

    // Each second's territories, outlined on this page's copy of the canvas...
    useEffect(() => {
        const top = stats.territories?.top ?? []
        outlines.current = top.flatMap(([color, , x, y], index) => {
            const edges = trace(known.current!, size, y * size + x, color, marks.current)
            return edges ? [{ rank: index + 1, x, y, edges }] : []
        })
        drawOutlines()
    }, [stats.territories])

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
            const [c, b, ...points] = (event as MessageEvent).data.split(',').map(Number)
            const rows = drag(points, b, size)
            const { colors, painted } = known.current!
            for (const [row, from, to] of rows) {
                colors.fill(c, row * size + from, row * size + to)
                painted.fill(1, row * size + from, row * size + to)
            }
            show(rows, null)
        })
        events.addEventListener('canvas', (event) => {
            load((event as MessageEvent).data)
            setVoted(false)
        })
        events.addEventListener('stats', (event) => setStats(JSON.parse((event as MessageEvent).data)))

        return () => events.close()
    }, [name])

    // Painting...

    /** The brush's top-left corner for a point on the screen, with the brush centred on it. */
    const corner = (at: Point): Point => {
        const v = view.current
        const half = Math.floor((brush - 1) / 2)
        const clamp = (value: number) => Math.min(size - 1, Math.max(0, Math.floor(value) - half))
        return { x: clamp((at.x - v.x) / v.scale), y: clamp((at.y - v.y) / v.scale) }
    }

    /** Sends the path the brush has been dragged through since the last send, which the page already shows. */
    const flush = () => {
        const current = gesture.current
        if (current?.kind !== 'paint') return
        clearTimeout(current.timer)
        current.timer = 0
        if (!current.path.length) return
        const [start, ...path] = current.path
        const rows = current.rows
        post('/api/strokes', { x: start.x, y: start.y, path: path.flatMap(({ x, y }) => [x, y]), color, brush, name, key }).then((response) => {
            if (!response.ok) show(rows, null)
            if (response.status === 429) {
                setLimited(true)
                setTimeout(() => setLimited(false), 1500)
            }
        })
        // The next send carries on from where this one ended...
        current.path = []
        current.rows = []
        current.sentAt = performance.now()
    }

    /** Drags the brush to a new corner: shows it at once, and sends it with the rest of its path soon. */
    const paintTo = (to: Point) => {
        const current = gesture.current
        if (current?.kind !== 'paint' || (to.x === current.last.x && to.y === current.last.y)) return
        // A step longer than the server takes goes in pieces...
        const from = current.last
        const pieces = Math.ceil(Math.max(Math.abs(to.x - from.x), Math.abs(to.y - from.y)) / maxReach)
        for (let piece = 1; piece <= pieces; piece++) {
            const point = { x: from.x + Math.round(((to.x - from.x) * piece) / pieces), y: from.y + Math.round(((to.y - from.y) * piece) / pieces) }
            if (!current.path.length) current.path.push(current.last)
            const rows = sweep(current.last, point, brush, size)
            show(rows, color)
            current.rows.push(...rows)
            current.path.push(point)
            current.last = point
            if (current.path.length > maxPoints) flush()
        }
        if (!current.timer) current.timer = window.setTimeout(flush, Math.max(0, current.sentAt + SEND_EVERY - performance.now()))
    }

    // Pointers: one paints or moves, as the mode says, and two always move and zoom...

    const local = (event: React.PointerEvent): Point => {
        const rect = viewport.current!.getBoundingClientRect()
        return { x: event.clientX - rect.left, y: event.clientY - rect.top }
    }

    const pinch = (): Gesture => {
        const [a, b] = [...pointers.current.values()]
        return { kind: 'pinch', distance: Math.hypot(a.x - b.x, a.y - b.y), middle: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 } }
    }

    /** Puts the brush down at a point on the screen. */
    const startPainting = (at: Point) => {
        if (!hasPainted.current) track('Paint on canvas')
        hasPainted.current = true
        const start = corner(at)
        const rows = sweep(start, start, brush, size)
        show(rows, color)
        gesture.current = { kind: 'paint', last: start, path: [start], rows, sentAt: 0, timer: 0 }
        flush()
    }

    const end = () => {
        if (gesture.current?.kind === 'waiting') clearTimeout(gesture.current.timer)
        flush()
        gesture.current = null
        setMoving(false)
    }

    const pointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
        event.currentTarget.setPointerCapture(event.pointerId)
        const at = local(event)
        pointers.current.set(event.pointerId, at)

        if (pointers.current.size === 2) {
            if (gesture.current?.kind === 'waiting') clearTimeout(gesture.current.timer)
            flush()
            gesture.current = pinch()
            setMoving(true)
            return
        }
        if (pointers.current.size > 2) return

        const panning = mode === 'move' || spaceHeld || (event.pointerType === 'mouse' && event.button !== 0)
        if (panning) {
            gesture.current = { kind: 'pan', last: at }
            setMoving(true)
            return
        }
        if (!joined) return nameInput.current?.focus()

        // A finger paints once it moves or stays, and a second finger soon after makes it a pinch instead...
        if (event.pointerType === 'touch') {
            const timer = window.setTimeout(() => gesture.current?.kind === 'waiting' && startPainting(gesture.current.at), TOUCH_WAIT)
            gesture.current = { kind: 'waiting', at, timer }
        } else {
            startPainting(at)
        }
    }

    const pointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
        if (!pointers.current.has(event.pointerId)) return
        const at = local(event)
        pointers.current.set(event.pointerId, at)
        const current = gesture.current

        if (current?.kind === 'pinch' && pointers.current.size === 2) {
            const next = pinch() as Extract<Gesture, { kind: 'pinch' }>
            pan(next.middle.x - current.middle.x, next.middle.y - current.middle.y)
            if (current.distance > 0) zoom(next.distance / current.distance, next.middle)
            gesture.current = next
        } else if (current?.kind === 'pan') {
            pan(at.x - current.last.x, at.y - current.last.y)
            current.last = at
        } else if (current?.kind === 'waiting' && Math.hypot(at.x - current.at.x, at.y - current.at.y) > 8) {
            clearTimeout(current.timer)
            startPainting(current.at)
            paintTo(corner(at))
        } else if (current?.kind === 'paint') {
            paintTo(corner(at))
        }
    }

    const pointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
        pointers.current.delete(event.pointerId)
        const left = [...pointers.current.values()]
        // A finger still down after a pinch keeps moving the view rather than painting...
        if (gesture.current?.kind === 'pinch' && left.length === 1) gesture.current = { kind: 'pan', last: left[0] }
        else if (left.length === 0) {
            // A tap that ended before it painted still leaves its dot...
            if (gesture.current?.kind === 'waiting') {
                clearTimeout(gesture.current.timer)
                startPainting(gesture.current.at)
            }
            end()
        }
    }

    const join = (event: FormEvent) => {
        event.preventDefault()
        const cleaned = draft.trim().slice(0, maxName)
        if (!cleaned) return
        store('name', cleaned)
        setName(cleaned)
        setEditing(false)
    }

    const vote = async () => {
        if (!seat.current) return
        const reset = !voted
        setVoted(reset)
        const response = await post('/api/votes', { token: seat.current, reset })
        if (!response.ok) setVoted(!reset)
    }

    const moves = mode === 'move' || spaceHeld
    const territories = stats.territories

    return (
        <ExhibitLayout title="Pixel canvas · Laravel Rust">
            <div className="pixel">
                <header>
                    <h1>Pixel canvas</h1>
                    <p className="lede">
                        Everyone on this page shares one canvas of a million pixels, and every stroke goes out to every open browser as it's
                        painted. Once a second the server maps every patch of touching pixels of one colour on it, and ranks the biggest
                        territories.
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

                        <div className="controls">
                            <div className="modes" role="radiogroup" aria-label="What dragging does">
                                <button role="radio" aria-checked={mode === 'paint'} onClick={() => setMode('paint')}>
                                    Paint
                                </button>
                                <button role="radio" aria-checked={mode === 'move'} onClick={() => setMode('move')}>
                                    Move
                                </button>
                            </div>
                            <div className="zoom">
                                <button aria-label="Zoom out" onClick={() => zoom(1 / 1.6)}>
                                    −
                                </button>
                                <button aria-label="Zoom in" onClick={() => zoom(1.6)}>
                                    +
                                </button>
                                <button className="fit" onClick={() => zoom(0)}>
                                    Whole canvas
                                </button>
                            </div>
                        </div>

                        <div
                            ref={viewport}
                            className={['board', moves ? 'moves' : '', moving ? 'moving' : '', !joined && !moves ? 'locked' : ''].join(' ')}
                            onPointerDown={pointerDown}
                            onPointerMove={pointerMove}
                            onPointerUp={pointerUp}
                            onPointerCancel={pointerUp}
                            onPointerEnter={() => (hovering.current = true)}
                            onPointerLeave={() => (hovering.current = false)}
                            onContextMenu={(event) => event.preventDefault()}
                        >
                            <canvas ref={board} width={size} height={size} style={{ width: size, height: size }} />
                            <canvas ref={overlay} className="outlines" />
                            {limited && <div className="limited">Slow down a little</div>}
                        </div>
                        <p className="hint">
                            <span className="fine">Scroll to zoom. Drag with Move on, the right button, or space held to move around.</span>
                            <span className="coarse">Pinch with two fingers to zoom and move, or turn on Move to drag with one.</span>
                        </p>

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
                                {BRUSHES.filter((size) => size <= maxBrush).map((size) => (
                                    <button
                                        key={size}
                                        role="radio"
                                        aria-checked={size === brush}
                                        aria-label={`${size} pixel brush`}
                                        className={size === brush ? 'brush selected' : 'brush'}
                                        onClick={() => setBrush(size)}
                                    >
                                        <span style={{ width: Math.min(size * 2 + 2, 30), height: Math.min(size * 2 + 2, 30), background: PALETTE[color] }} />
                                    </button>
                                ))}
                            </div>
                        </div>

                        <Labelling territories={territories} php={php} />
                    </section>

                    <aside>
                        <h2>Biggest territories</h2>
                        <ol className="roster territories">
                            {territories?.top.map(([color, size, x, y, painter], index) => (
                                <li key={`${x},${y}`} className={painter === name ? 'me' : ''}>
                                    <span className="rank">{index + 1}</span>
                                    <span className="chip" style={{ background: PALETTE[color] }} />
                                    <button className="name" onClick={() => visit(x, y)} title="Show it">
                                        {painter || 'Nobody'}
                                    </button>
                                    <span className="count">{count(size)} px</span>
                                </li>
                            ))}
                            {territories && territories.top.length === 0 && <li className="empty">Nobody has painted yet</li>}
                            {!territories && <li className="empty">Mapping the canvas…</li>}
                        </ol>
                        <p className="watching">A territory is touching pixels of one colour, and it's whoever painted most of it.</p>

                        <h2 className="here">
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

/** This second's labelling on the server, beside how long the same code takes in PHP. */
function Labelling({ territories, php }: { territories: Territories | null; php: Props['php'] }) {
    const rust = territories?.micros ?? 0
    const lanes: [name: string, micros: number, approximate: boolean][] = [
        ['Rust, on this server', rust, false],
        ['PHP 8.4, JIT on', rust * php.jit, true],
        ['PHP 8.4, JIT off', rust * php.noJit, true],
    ]

    return (
        <div className="labelling">
            <h2>Mapping the territories</h2>
            <p className="figure">
                {territories ? (
                    <>
                        <strong>{count(territories.pixels)}</strong> pixels labelled in <strong>{milliseconds(territories.micros)} ms</strong>, into{' '}
                        {count(territories.regions)} regions
                    </>
                ) : (
                    'Waiting for the first map…'
                )}
            </p>
            <div className="lanes">
                {lanes.map(([name, micros, approximate]) => (
                    <div className="lane" key={name}>
                        <span className="lane-name">{name}</span>
                        <span className="bar">
                            <span style={{ width: `${rust ? (micros / (rust * php.noJit)) * 100 : 0}%` }} />
                        </span>
                        <span className="lane-time">
                            {approximate ? 'about ' : ''}
                            {micros >= 10_000 ? Math.round(micros / 1000) : milliseconds(micros)} ms
                        </span>
                    </div>
                ))}
            </div>
            <p className="note">
                The PHP lanes don't run PHP. The labelling is written twice, in Rust and in PHP, line for line, and the two find the same
                regions. On one core of the same machine PHP took {php.jit}× as long with its JIT and {php.noJit}× as long without, so its lanes
                are this second's Rust time multiplied by those.
            </p>
        </div>
    )
}

/** Reads the canvas as the server sends it: runs of a base-32 digit, the colour plus 16 where nobody painted it, and a length. */
function decode(runs: string, size: number): Known {
    const colors = new Uint8Array(size * size)
    const painted = new Uint8Array(size * size)
    let at = 0
    for (const run of runs.split(',')) {
        const digit = parseInt(run[0], 32)
        const length = Number(run.slice(1))
        colors.fill(digit & 15, at, at + length)
        if (digit < 16) painted.fill(1, at, at + length)
        at += length
    }
    return { colors, painted }
}

/**
 * The rows a brush covers dragged in a straight line from one top-left corner to another, stamped
 * at every pixel along the way. The server sweeps with the same arithmetic (src/canvas.rs).
 */
function sweep(from: Point, to: Point, brush: number, size: number): Row[] {
    const [dx, dy] = [to.x - from.x, to.y - from.y]
    const steps = Math.max(Math.abs(dx), Math.abs(dy))
    const along = (d: number, step: number) => (steps === 0 ? 0 : Math.floor((2 * d * step + steps) / (2 * steps)))

    const top = Math.min(from.y, to.y)
    const bottom = Math.min(Math.max(from.y, to.y) + brush, size)
    const spans = Array.from({ length: bottom - top }, () => [Infinity, 0])
    for (let step = 0; step <= steps; step++) {
        const x = from.x + along(dx, step)
        const y = from.y + along(dy, step)
        for (let row = y; row < Math.min(y + brush, size); row++) {
            const span = spans[row - top]
            span[0] = Math.min(span[0], x)
            span[1] = Math.max(span[1], Math.min(x + brush, size))
        }
    }

    return spans.flatMap(([left, right], row) => (left < right ? [[top + row, left, right] as Row] : []))
}

/** The rows a brush covers dragged through corners given as x then y for each. */
function drag(points: number[], brush: number, size: number): Row[] {
    const corners = Array.from({ length: points.length / 2 }, (_, i) => ({ x: points[2 * i], y: points[2 * i + 1] }))
    if (corners.length === 1) return sweep(corners[0], corners[0], brush, size)
    return corners.slice(1).flatMap((corner, i) => sweep(corners[i], corner, brush, size))
}

let mark = 0

/**
 * The outline of the territory whose first pixel is `start`, as this page's copy of the canvas has
 * it: painted pixels of `color` that touch it, found by filling from it. Null when that pixel has
 * since been painted over.
 */
function trace({ colors, painted }: Known, size: number, start: number, color: number, marks: Int32Array): number[] | null {
    if (colors[start] !== color || !painted[start]) return null
    mark++
    const inside = (i: number) => marks[i] !== mark && colors[i] === color && painted[i] === 1
    const stack = [start]
    marks[start] = mark
    let [minX, minY, maxX, maxY] = [size, size, 0, 0]
    while (stack.length) {
        const i = stack.pop()!
        const [x, y] = [i % size, Math.floor(i / size)]
        ;[minX, minY, maxX, maxY] = [Math.min(minX, x), Math.min(minY, y), Math.max(maxX, x), Math.max(maxY, y)]
        for (const [next, ok] of [[i - 1, x > 0], [i + 1, x < size - 1], [i - size, y > 0], [i + size, y < size - 1]] as const) {
            if (ok && inside(next)) {
                marks[next] = mark
                stack.push(next)
            }
        }
    }

    // An edge wherever a pixel of the territory meets one that isn't, joined into straight runs...
    const at = (x: number, y: number) => x >= 0 && y >= 0 && x < size && y < size && marks[y * size + x] === mark
    const edges: number[] = []
    for (let y = minY; y <= maxY + 1; y++) {
        let run = -1
        for (let x = minX; x <= maxX + 1; x++) {
            const edge = x <= maxX && at(x, y) !== at(x, y - 1)
            if (edge && run < 0) run = x
            if (!edge && run >= 0) {
                edges.push(run, y, x, y)
                run = -1
            }
        }
    }
    for (let x = minX; x <= maxX + 1; x++) {
        let run = -1
        for (let y = minY; y <= maxY + 1; y++) {
            const edge = y <= maxY && at(x, y) !== at(x - 1, y)
            if (edge && run < 0) run = y
            if (!edge && run >= 0) {
                edges.push(x, run, x, y)
                run = -1
            }
        }
    }
    return edges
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

    .pixel .controls { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 10px; margin-bottom: 10px; }
    .pixel .modes { display: flex; padding: 3px; border: 1px solid var(--ink); border-radius: 999px; }
    .pixel .modes button { height: 38px; padding: 0 20px; border: 0; border-radius: 999px; background: transparent; color: var(--ink); font-weight: 700; }
    .pixel .modes button[aria-checked="true"] { background: var(--button); color: var(--button-ink); }
    .pixel .zoom { display: flex; gap: 6px; }
    .pixel .zoom button { min-width: 44px; height: 44px; padding: 0 14px; border: 1px solid var(--rule); border-radius: 999px; background: transparent;
        color: var(--ink); font-size: 18px; font-weight: 700; transition: border-color var(--duration-state) ease-out; }
    .pixel .zoom button.fit { font-size: 15px; }
    .pixel .zoom button:hover { border-color: var(--ink); }

    .pixel .board { position: relative; aspect-ratio: 1; overflow: hidden; background: #000; touch-action: none; user-select: none; -webkit-user-select: none; cursor: crosshair; }
    .pixel .board.moves { cursor: grab; }
    .pixel .board.moving { cursor: grabbing; }
    .pixel .board.locked { cursor: not-allowed; }
    .pixel .board canvas { position: absolute; left: 0; top: 0; transform-origin: 0 0; image-rendering: pixelated; }
    .pixel .board canvas.outlines { width: 100%; height: 100%; pointer-events: none; }
    .pixel .limited { position: absolute; left: 50%; top: 12px; translate: -50% 0; padding: 6px 14px; border-radius: 999px;
        background: var(--color-energy); color: var(--color-charcoal); font-size: 14px; font-weight: 700; white-space: nowrap; }
    .pixel .hint { margin-top: 8px; color: var(--ink-soft); font-size: 14px; }
    .pixel .hint .coarse { display: none; }
    @media (pointer: coarse) { .pixel .hint .coarse { display: inline; } .pixel .hint .fine { display: none; } }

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

    .pixel .labelling { margin-top: 32px; padding-top: 20px; border-top: 1px solid var(--rule); }
    .pixel .labelling h2 { margin-bottom: 6px; font-size: 18px; }
    .pixel .figure { margin: 0 0 14px; font-size: 16px; color: var(--ink-soft); font-variant-numeric: tabular-nums; }
    .pixel .figure strong { color: var(--ink); }
    .pixel .lanes { display: grid; gap: 8px; }
    .pixel .lane { display: grid; grid-template-columns: 9.5em minmax(0, 1fr) 6.5em; align-items: center; gap: 12px; font-size: 14px; }
    .pixel .lane-name { color: var(--ink-soft); }
    .pixel .lane-time { text-align: right; font-weight: 700; font-variant-numeric: tabular-nums; }
    .pixel .bar { height: 10px; background: var(--tint); }
    .pixel .bar span { display: block; height: 100%; min-width: 2px; background: var(--button); transition: width var(--duration-state) ease-out; }
    .pixel .lane + .lane .bar span { background: var(--ink-soft); }
    .pixel .note { margin-top: 14px; color: var(--ink-soft); font-size: 14px; }

    .pixel aside h2 { display: flex; align-items: center; gap: 8px; margin-bottom: 10px; font-size: 18px; }
    .pixel .roster { max-height: 360px; overflow-y: auto; font-size: 15px; }
    .pixel .roster li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 7px 0; border-bottom: 1px solid var(--rule); }
    .pixel .roster li.me .name { font-weight: 700; background-image: linear-gradient(to top, var(--highlight)); }
    .pixel .roster .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .pixel .roster .voted { margin-left: 6px; color: var(--ink-soft); }
    .pixel .roster .count, .pixel .roster .empty { color: var(--ink-soft); }
    .pixel .territories { max-height: none; }
    .pixel .territories .chip { flex: none; width: 14px; height: 14px; box-shadow: inset 0 0 0 1px var(--rule); }
    .pixel .territories button.name { margin-right: auto; padding: 0; border: 0; background: none; color: var(--ink); font: inherit; text-align: left;
        text-decoration: underline; text-decoration-color: var(--rule); text-underline-offset: 3px; }
    .pixel .territories button.name:hover { text-decoration-color: var(--ink); }
    .pixel .here, .pixel .all-time { margin-top: 36px; }
    .pixel .leaders { max-height: none; }
    .pixel .roster .rank { min-width: 2ch; color: var(--ink-soft); font-variant-numeric: tabular-nums; }
    .pixel .leaders .name { margin-right: auto; }
    .pixel .roster .count { font-variant-numeric: tabular-nums; white-space: nowrap; }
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
