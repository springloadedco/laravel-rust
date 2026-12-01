import { Head } from '@inertiajs/react'
import { FormEvent, useEffect, useRef, useState } from 'react'

const REPOSITORY = 'https://github.com/springloadedco/laravel-rust'

// The Laravel logo's outline, from Simple Icons, on a 24 × 24 grid.
const LOGO = new Path2D(
    'M23.642 5.43a.364.364 0 01.014.1v5.149c0 .135-.073.26-.189.326l-4.323 2.49v4.934a.378.378 0 01-.188.326L9.93 23.949a.316.316 0 01-.066.027c-.008.002-.016.008-.024.01a.348.348 0 01-.192 0c-.011-.002-.02-.008-.03-.012-.02-.008-.042-.014-.062-.025L.533 18.755a.376.376 0 01-.189-.326V2.974c0-.033.005-.066.014-.098.003-.012.01-.02.014-.032a.369.369 0 01.023-.058c.004-.013.015-.022.023-.033l.033-.045c.012-.01.025-.018.037-.027.014-.012.027-.024.041-.034H.53L5.043.05a.375.375 0 01.375 0L9.93 2.647h.002c.015.01.027.021.04.033l.038.027c.013.014.02.03.033.045.008.011.02.021.025.033.01.02.017.038.024.058.003.011.01.021.013.032.01.031.014.064.014.098v9.652l3.76-2.164V5.527c0-.033.004-.066.013-.098.003-.01.01-.02.013-.032a.487.487 0 01.024-.059c.007-.012.018-.02.025-.033.012-.015.021-.03.033-.043.012-.012.025-.02.037-.028.014-.01.026-.023.041-.032h.001l4.513-2.598a.375.375 0 01.375 0l4.513 2.598c.016.01.027.021.042.031.012.01.025.018.036.028.013.014.022.03.034.044.008.012.019.021.024.033.011.02.018.04.024.06.006.01.012.021.015.032zm-.74 5.032V6.179l-1.578.908-2.182 1.256v4.283zm-4.51 7.75v-4.287l-2.147 1.225-6.126 3.498v4.325zM1.093 3.624v14.588l8.273 4.761v-4.325l-4.322-2.445-.002-.003H5.04c-.014-.01-.025-.021-.04-.031-.011-.01-.024-.018-.035-.027l-.001-.002c-.013-.012-.021-.025-.031-.039-.01-.012-.021-.023-.028-.037v-.002c-.008-.014-.013-.031-.02-.047-.006-.016-.014-.027-.018-.043a.49.49 0 01-.008-.057c-.002-.014-.006-.027-.006-.041V5.789l-2.18-1.257zM5.23.81L1.47 2.974l3.76 2.164 3.758-2.164zm1.956 13.505l2.182-1.256V3.624l-1.58.91-2.182 1.255v9.435zm11.581-10.95l-3.76 2.163 3.76 2.163 3.759-2.164zm-.376 4.978L16.21 7.087 14.63 6.18v4.283l2.182 1.256 1.58.908zm-8.65 9.654l5.514-3.148 2.756-1.572-3.757-2.163-4.323 2.489-3.941 2.27z',
)

const AVATAR = 22
const FRAME_MS = 50

type Room = { width: number; height: number }
type Summary = {
    here?: number
    leaders?: [string, number][]
    introductions?: number
    recent?: [string, string][]
    tickMicros?: number
    slowestTickMicros?: number
    messagesPerSecond?: number
    memory?: number
}
type Position = { x: number; y: number; waving: boolean }
type Toast = { id: number; text: string; tone: 'good' | 'info' }

function hue(name: string) {
    let hash = 0
    for (const c of name.toLowerCase()) hash = (hash * 31 + c.charCodeAt(0)) >>> 0
    return hash % 360
}

export default function RoomPage({ summary: initialSummary }: { summary: Summary }) {
    const canvas = useRef<HTMLCanvasElement>(null)
    const socket = useRef<WebSocket | null>(null)
    const me = useRef<number | null>(null)
    const room = useRef<Room>({ width: 2000, height: 1250 })
    const hiRadius = useRef(150)
    const names = useRef(new Map<number, string>())
    const previous = useRef(new Map<number, Position>())
    const current = useRef(new Map<number, Position>())
    const frameAt = useRef(0)
    // Who said hi to me, and when, so they glow until I answer or the window passes.
    const callers = useRef(new Map<number, number>())

    const [name, setName] = useState(() => localStorage.getItem('name') ?? '')
    const [draft, setDraft] = useState(name)
    const [playing, setPlaying] = useState(false)
    const [connected, setConnected] = useState(false)
    const [summary, setSummary] = useState<Summary>(initialSummary)
    const [toasts, setToasts] = useState<Toast[]>([])

    const toast = (text: string, tone: Toast['tone']) => {
        const id = Math.random()
        setToasts((all) => [...all.slice(-2), { id, text, tone }])
        setTimeout(() => setToasts((all) => all.filter((t) => t.id !== id)), 3500)
    }

    const send = (message: object) => {
        if (socket.current?.readyState === WebSocket.OPEN) socket.current.send(JSON.stringify(message))
    }

    // Connect while playing, and reconnect a second after any drop...
    useEffect(() => {
        if (!playing) return
        let stopped = false
        let retry: ReturnType<typeof setTimeout>

        const connect = () => {
            const protocol = location.protocol === 'https:' ? 'wss' : 'ws'
            const ws = new WebSocket(`${protocol}://${location.host}/room?name=${encodeURIComponent(name)}`)
            socket.current = ws
            ws.onopen = () => setConnected(true)
            ws.onclose = () => {
                setConnected(false)
                if (!stopped) retry = setTimeout(connect, 1000)
            }
            ws.onmessage = (event) => {
                const m = JSON.parse(event.data)
                switch (m.t) {
                    case 'f': {
                        previous.current = current.current
                        current.current = new Map(m.p.map(([id, x, y, w]: number[]) => [id, { x, y, waving: w === 1 }]))
                        frameAt.current = performance.now()
                        break
                    }
                    case 'welcome':
                        me.current = m.id
                        room.current = m.room
                        hiRadius.current = m.hiRadius
                        names.current = new Map(Object.entries(m.people).map(([id, n]) => [Number(id), n as string]))
                        names.current.set(m.id, name)
                        callers.current.clear()
                        break
                    case 'join':
                        names.current.set(m.id, m.name)
                        break
                    case 'leave':
                        names.current.delete(m.id)
                        callers.current.delete(m.id)
                        break
                    case 'hi':
                        if (!callers.current.has(m.from)) toast(`${m.name} says hi. Press Space to say hi back.`, 'info')
                        callers.current.set(m.from, performance.now())
                        break
                    case 'met':
                        toast(m.new ? `You met ${m.name}!` : `You've already met ${m.name}.`, m.new ? 'good' : 'info')
                        for (const [id, n] of names.current) if (n === m.name) callers.current.delete(id)
                        break
                    case 'stats':
                        setSummary(m)
                        break
                }
            }
        }

        connect()
        return () => {
            stopped = true
            clearTimeout(retry)
            socket.current?.close()
        }
    }, [playing, name])

    // Arrow keys and WASD walk, and Space says hi...
    useEffect(() => {
        if (!playing) return
        const held = new Set<string>()
        const keys: Record<string, [number, number]> = {
            ArrowUp: [0, -1], w: [0, -1], ArrowDown: [0, 1], s: [0, 1],
            ArrowLeft: [-1, 0], a: [-1, 0], ArrowRight: [1, 0], d: [1, 0],
        }
        const walk = () => {
            let x = 0, y = 0
            for (const key of held) [x, y] = [x + keys[key][0], y + keys[key][1]]
            send({ t: 'walk', x, y })
        }
        const down = (event: KeyboardEvent) => {
            if (event.target instanceof HTMLInputElement) return
            const key = event.key.length === 1 ? event.key.toLowerCase() : event.key
            if (key === ' ') {
                event.preventDefault()
                if (!event.repeat) send({ t: 'hi' })
            } else if (keys[key] && !held.has(key)) {
                event.preventDefault()
                held.add(key)
                walk()
            }
        }
        const up = (event: KeyboardEvent) => {
            const key = event.key.length === 1 ? event.key.toLowerCase() : event.key
            if (held.delete(key)) walk()
        }
        window.addEventListener('keydown', down)
        window.addEventListener('keyup', up)
        return () => {
            window.removeEventListener('keydown', down)
            window.removeEventListener('keyup', up)
        }
    }, [playing])

    // Draw every animation frame, easing each person from their last position to their newest...
    useEffect(() => {
        let raf = 0
        const draw = () => {
            raf = requestAnimationFrame(draw)
            const element = canvas.current
            if (!element) return
            const ratio = window.devicePixelRatio || 1
            const width = element.clientWidth, height = element.clientHeight
            if (element.width !== width * ratio || element.height !== height * ratio) {
                element.width = width * ratio
                element.height = height * ratio
            }
            const context = element.getContext('2d')!
            context.setTransform(ratio, 0, 0, ratio, 0, 0)

            const t = Math.min(1, (performance.now() - frameAt.current) / FRAME_MS)
            const positions = new Map<number, Position>()
            for (const [id, now] of current.current) {
                const before = previous.current.get(id) ?? now
                positions.set(id, { x: before.x + (now.x - before.x) * t, y: before.y + (now.y - before.y) * t, waving: now.waving })
            }

            const { width: roomWidth, height: roomHeight } = room.current
            const scale = Math.min(width / 1100, height / 700, 1.4)
            const mine = me.current !== null ? positions.get(me.current) : undefined
            const focus = mine ?? { x: roomWidth / 2, y: roomHeight / 2 }
            const camera = {
                x: Math.min(Math.max(focus.x - width / 2 / scale, Math.min(0, roomWidth - width / scale) / 2 - 40), roomWidth - width / scale + 40),
                y: Math.min(Math.max(focus.y - height / 2 / scale, Math.min(0, roomHeight - height / scale) / 2 - 40), roomHeight - height / scale + 40),
            }

            context.fillStyle = '#07070a'
            context.fillRect(0, 0, width, height)
            context.save()
            context.scale(scale, scale)
            context.translate(-camera.x, -camera.y)

            // The floor, its tiles, and the logo in the middle...
            context.fillStyle = '#121218'
            context.fillRect(0, 0, roomWidth, roomHeight)
            context.strokeStyle = '#1b1b23'
            context.lineWidth = 1
            for (let x = 100; x < roomWidth; x += 100) line(context, x, 0, x, roomHeight)
            for (let y = 100; y < roomHeight; y += 100) line(context, 0, y, roomWidth, y)
            context.save()
            context.translate(roomWidth / 2 - 260, roomHeight / 2 - 260)
            context.scale(520 / 24, 520 / 24)
            context.fillStyle = '#ff2d2014'
            context.fill(LOGO)
            context.restore()
            context.strokeStyle = '#ff2d20'
            context.lineWidth = 4
            context.strokeRect(0, 0, roomWidth, roomHeight)

            if (mine) {
                context.setLineDash([8, 10])
                context.strokeStyle = '#ffffff2a'
                context.lineWidth = 2
                circle(context, mine.x, mine.y, hiRadius.current)
                context.stroke()
                context.setLineDash([])
            }

            const now = performance.now()
            for (const [id, at] of callers.current) if (now - at > 10_000) callers.current.delete(id)

            for (const [id, p] of positions) {
                const who = names.current.get(id) ?? '…'
                const calling = callers.current.has(id)
                if (calling) {
                    context.strokeStyle = `rgba(255, 163, 0, ${0.5 + 0.5 * Math.sin(now / 150)})`
                    context.lineWidth = 4
                    circle(context, p.x, p.y, AVATAR + 8)
                    context.stroke()
                }
                context.fillStyle = `hsl(${hue(who)} 70% 55%)`
                circle(context, p.x, p.y, AVATAR)
                context.fill()
                if (id === me.current) {
                    context.strokeStyle = '#fff'
                    context.lineWidth = 3
                    context.stroke()
                }
                context.fillStyle = '#0b0b0f'
                context.font = '700 20px ui-sans-serif, system-ui, sans-serif'
                context.textAlign = 'center'
                context.textBaseline = 'middle'
                context.fillText(who.slice(0, 1).toUpperCase(), p.x, p.y + 1)
                context.fillStyle = id === me.current ? '#fff' : '#c8c8d0'
                context.font = '600 14px ui-sans-serif, system-ui, sans-serif'
                context.fillText(who, p.x, p.y + AVATAR + 14)

                if (p.waving) bubble(context, p.x, p.y - AVATAR - 24, '👋 hi!')
            }

            context.restore()
        }
        draw()
        return () => cancelAnimationFrame(raf)
    }, [])

    const walkTo = (event: React.PointerEvent<HTMLCanvasElement>) => {
        if (!playing) return
        const element = canvas.current!
        const rect = element.getBoundingClientRect()
        const { width: roomWidth, height: roomHeight } = room.current
        const width = element.clientWidth, height = element.clientHeight
        const scale = Math.min(width / 1100, height / 700, 1.4)
        const mine = me.current !== null ? current.current.get(me.current) : undefined
        const focus = mine ?? { x: roomWidth / 2, y: roomHeight / 2 }
        const cameraX = Math.min(Math.max(focus.x - width / 2 / scale, Math.min(0, roomWidth - width / scale) / 2 - 40), roomWidth - width / scale + 40)
        const cameraY = Math.min(Math.max(focus.y - height / 2 / scale, Math.min(0, roomHeight - height / scale) / 2 - 40), roomHeight - height / scale + 40)
        send({ t: 'go', x: (event.clientX - rect.left) / scale + cameraX, y: (event.clientY - rect.top) / scale + cameraY })
    }

    const join = (event: FormEvent) => {
        event.preventDefault()
        const cleaned = draft.trim().slice(0, 20)
        if (!cleaned) return
        localStorage.setItem('name', cleaned)
        setName(cleaned)
        setPlaying(true)
    }

    return (
        <main className="page">
            <Head title="Laravel for Rust" />
            <p className="eyebrow">Laravel for Rust</p>
            <p className="about">
                Walk around and say hi. When someone says hi back, you've met. Whoever meets the most people
                wins.
            </p>

            <div className="layout">
                <section className="stage">
                    <canvas ref={canvas} onPointerDown={walkTo} />
                    {!playing && (
                        <form className="join" onSubmit={join}>
                            <input
                                value={draft}
                                onChange={(event) => setDraft(event.target.value)}
                                maxLength={20}
                                placeholder="Your name"
                                aria-label="Your name"
                                autoFocus
                            />
                            <button type="submit" disabled={!draft.trim()}>
                                Enter the room
                            </button>
                        </form>
                    )}
                    {playing && !connected && <div className="notice">Connecting…</div>}
                    <div className="toasts">
                        {toasts.map((t) => (
                            <div key={t.id} className={`toast ${t.tone}`}>
                                {t.text}
                            </div>
                        ))}
                    </div>
                    {playing && (
                        <div className="controls">
                            <span>Arrows or WASD to walk, or tap where to go</span>
                            <button onClick={() => send({ t: 'hi' })}>👋 Say hi (Space)</button>
                        </div>
                    )}
                </section>

                <aside>
                    <h2>Most people met</h2>
                    <ol className="leaders">
                        {(summary.leaders ?? []).map(([who, count]) => (
                            <li key={who} className={who.toLowerCase() === name.toLowerCase() ? 'me' : ''}>
                                <span className="name">{who}</span>
                                <span className="count">{count}</span>
                            </li>
                        ))}
                        {!summary.leaders?.length && <li className="empty">Nobody has met yet</li>}
                    </ol>

                    <h2>Just met</h2>
                    <ul className="feed">
                        {(summary.recent ?? []).map(([a, b]) => (
                            <li key={`${a}-${b}`}>
                                {a} 👋 {b}
                            </li>
                        ))}
                        {!summary.recent?.length && <li className="empty">Introductions show up here</li>}
                    </ul>
                </aside>
            </div>

            <footer className="stats">
                <Stat value={(summary.here ?? 0).toLocaleString()} label="in the room" />
                <Stat value={(summary.introductions ?? 0).toLocaleString()} label="introductions" />
                <Stat value={`${summary.tickMicros ?? 0} µs`} label="per room update, 60 a second" />
                <Stat value={(summary.messagesPerSecond ?? 0).toLocaleString()} label="messages out a second" />
                <Stat value={`${((summary.memory ?? 0) / 1024 / 1024).toFixed(1)} MB`} label="server memory" />
            </footer>
            <p className="how">
                The whole room runs inside one Laravel for Rust app: every position, greeting, and score lives in
                memory, with no Redis and no workers. <a href={REPOSITORY}>See the code</a> or{' '}
                <a href="/canvas">paint on the canvas</a>.
            </p>

            <style>{CSS}</style>
        </main>
    )
}

function line(context: CanvasRenderingContext2D, x1: number, y1: number, x2: number, y2: number) {
    context.beginPath()
    context.moveTo(x1, y1)
    context.lineTo(x2, y2)
    context.stroke()
}

function circle(context: CanvasRenderingContext2D, x: number, y: number, r: number) {
    context.beginPath()
    context.arc(x, y, r, 0, Math.PI * 2)
}

function bubble(context: CanvasRenderingContext2D, x: number, y: number, text: string) {
    context.font = '600 15px ui-sans-serif, system-ui, sans-serif'
    const width = context.measureText(text).width + 18
    context.fillStyle = '#fff'
    context.beginPath()
    context.roundRect(x - width / 2, y - 15, width, 28, 14)
    context.fill()
    context.fillStyle = '#0b0b0f'
    context.textAlign = 'center'
    context.textBaseline = 'middle'
    context.fillText(text, x, y)
}

function Stat({ value, label }: { value: string; label: string }) {
    return (
        <span className="stat">
            <strong>{value}</strong> {label}
        </span>
    )
}

const CSS = `
    body { margin: 0; background: #0b0b0f; color: #e8e8ee; font-family: ui-sans-serif, system-ui, sans-serif; }
    a { color: #e8e8ee; }
    button { font: inherit; }
    .page { max-width: 1180px; margin: 0 auto; padding: 32px 20px 48px; }
    .eyebrow { color: #ff2d20; font-weight: 700; letter-spacing: .08em; text-transform: uppercase; font-size: 12px; margin: 0 0 8px; }
    .about { color: #a0a0ab; font-size: 15px; line-height: 1.55; margin: 0 0 20px; max-width: 640px; }
    .layout { display: grid; grid-template-columns: minmax(0, 1fr) 260px; gap: 24px; align-items: start; }
    @media (max-width: 860px) { .layout { grid-template-columns: minmax(0, 1fr); } }

    .stage { position: relative; }
    canvas { display: block; width: 100%; aspect-ratio: 16 / 10; border-radius: 10px; border: 1px solid #22222a; touch-action: none; cursor: pointer; }
    .join { position: absolute; inset: 0; display: flex; gap: 8px; align-items: center; justify-content: center; background: #07070acc; border-radius: 10px; padding: 20px; }
    .join input { width: 220px; max-width: 50%; background: #16161c; border: 1px solid #2a2a33; color: #e8e8ee; border-radius: 6px; padding: 10px 12px; font-size: 16px; }
    .join input:focus { outline: 2px solid #ff2d20; outline-offset: -1px; }
    .join button, .controls button { background: #ff2d20; color: #fff; border: 0; border-radius: 6px; padding: 10px 16px; font-weight: 600; cursor: pointer; }
    .join button:disabled { opacity: .4; cursor: not-allowed; }
    .notice { position: absolute; top: 14px; left: 50%; transform: translateX(-50%); background: #16161c; padding: 6px 12px; border-radius: 999px; font-size: 13px; color: #a0a0ab; }
    .toasts { position: absolute; top: 14px; left: 14px; display: flex; flex-direction: column; gap: 8px; pointer-events: none; }
    .toast { padding: 8px 12px; border-radius: 8px; font-size: 14px; font-weight: 600; background: #16161ce6; border: 1px solid #2a2a33; }
    .toast.good { background: #ff2d20; border-color: #ff2d20; color: #fff; }
    .controls { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-top: 10px; color: #8a8a96; font-size: 13px; }

    aside h2 { font-size: 13px; text-transform: uppercase; letter-spacing: .06em; color: #8a8a96; margin: 4px 0 10px; }
    .leaders, .feed { list-style: none; margin: 0 0 24px; padding: 0; font-size: 14px; }
    .leaders { counter-reset: rank; }
    .leaders li { display: flex; gap: 10px; padding: 6px 0; border-bottom: 1px solid #1a1a21; counter-increment: rank; }
    .leaders li::before { content: counter(rank); color: #55555f; width: 16px; font-variant-numeric: tabular-nums; }
    .leaders li.me .name { color: #ff2d20; font-weight: 600; }
    .leaders .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .leaders .count { color: #8a8a96; font-variant-numeric: tabular-nums; }
    .feed li { padding: 5px 0; color: #c8c8d0; }
    .leaders .empty::before { content: none; }
    .empty { color: #55555f !important; }

    .stats { display: flex; flex-wrap: wrap; gap: 8px 20px; font-size: 13px; color: #8a8a96;
        border-top: 1px solid #22222a; padding-top: 16px; margin-top: 24px; font-variant-numeric: tabular-nums; }
    .stat strong { color: #e8e8ee; font-weight: 600; }
    .how { color: #8a8a96; font-size: 13px; line-height: 1.55; margin: 10px 0 0; max-width: 680px; }
`
